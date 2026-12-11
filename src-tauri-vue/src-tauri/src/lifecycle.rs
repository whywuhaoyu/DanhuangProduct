//! 同运行目录单实例与按秒结算的陪伴计时；不同隔离目录互不阻断。
use crate::{commands::AppState, runtime::RuntimeStore, windows};
use serde::Serialize;
#[cfg(windows)]
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions, TryLockError},
    io::Read,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

const LOCK_FILE: &str = ".danhuang-instance.lock";
const WAKE_FILE: &str = ".danhuang-instance-wake";
pub struct RuntimeInstance {
    _file: File,
}

pub fn acquire(root: &Path) -> Result<Option<RuntimeInstance>, String> {
    let root = root
        .canonicalize()
        .map_err(|_| "运行目录不可用".to_string())?;
    // 不截断锁文件；内核锁随句柄关闭释放，不依赖删除锁文件或结束其他进程。
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(LOCK_FILE))
        .map_err(|_| "无法创建运行目录实例锁".to_string())?;
    match file.try_lock() {
        Ok(()) => Ok(Some(RuntimeInstance { _file: file })),
        Err(TryLockError::WouldBlock) => {
            fs::write(root.join(WAKE_FILE), Uuid::new_v4().to_string())
                .map_err(|_| "程序已运行，但无法唤起已有窗口".to_string())?;
            #[cfg(windows)]
            signal_windows_wake_event(&root);
            Ok(None)
        }
        Err(_) => Err("无法锁定运行目录，请确认目录可写".into()),
    }
}

#[cfg(windows)]
fn wake_event_name(root: &Path) -> Vec<u16> {
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let hash = Sha256::digest(canonical.to_string_lossy().as_bytes());
    let mut name = String::from("Local\\DanhuangWake_");
    for byte in &hash[..12] {
        use std::fmt::Write;
        let _ = write!(&mut name, "{byte:02x}");
    }
    name.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn signal_windows_wake_event(root: &Path) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    let name = wake_event_name(root);
    unsafe {
        let handle = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if !handle.is_null() {
            let _ = SetEvent(handle);
            let _ = CloseHandle(handle);
        }
    }
}

pub fn watch_wake(app: AppHandle, root: PathBuf) {
    #[cfg(windows)]
    {
        thread::spawn(move || {
            use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
            use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
            let name = wake_event_name(&root);
            let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
            if !handle.is_null() {
                // 内核事件零轮询阻塞，零磁盘读写，唤醒瞬时响应。
                loop {
                    let wait = unsafe { WaitForSingleObject(handle, INFINITE) };
                    if wait == WAIT_OBJECT_0 {
                        let _ = windows::show_window(&app, "main", true);
                    } else {
                        break;
                    }
                }
                unsafe { let _ = CloseHandle(handle); }
                return;
            }
            watch_wake_polling(app, root);
        });
    }
    #[cfg(not(windows))]
    {
        thread::spawn(move || watch_wake_polling(app, root));
    }
}

fn watch_wake_polling(app: AppHandle, root: PathBuf) {
    let mut last = read_wake_signal(&root);
    loop {
        thread::sleep(Duration::from_millis(400));
        let signal = read_wake_signal(&root);
        if signal != last && Uuid::parse_str(signal.trim()).is_ok() {
            last = signal;
            let _ = windows::show_window(&app, "main", true);
        }
    }
}

fn read_wake_signal(root: &Path) -> String {
    let mut signal = String::new();
    if let Ok(file) = File::open(root.join(WAKE_FILE)) {
        let _ = file.take(80).read_to_string(&mut signal);
    }
    signal
}

struct ActiveCompanion {
    pet_id: String,
    since: Instant,
}
#[derive(Default)]
pub struct CompanionClock(Mutex<Option<ActiveCompanion>>);

impl CompanionClock {
    // 调用者必须先持AppState的同一io锁，保证切宠、后台结算、退出不会重复累计。
    pub fn flush_locked(&self, store: &RuntimeStore) -> Result<(), String> {
        let current = store.current_pet_id()?;
        let mut clock = self
            .0
            .lock()
            .map_err(|_| "陪伴计时状态不可用".to_string())?;
        let Some(active) = clock.as_mut() else {
            *clock = Some(ActiveCompanion {
                pet_id: current,
                since: Instant::now(),
            });
            return Ok(());
        };
        let seconds = active.since.elapsed().as_secs();
        if seconds > 0 && !active.pet_id.is_empty() && store.pet_entry(&active.pet_id).is_ok() {
            store.add_companion_seconds(&active.pet_id, seconds)?;
            active.since += Duration::from_secs(seconds);
        }
        if active.pet_id != current {
            *active = ActiveCompanion {
                pet_id: current,
                since: Instant::now(),
            };
        }
        Ok(())
    }

    pub fn switched_locked(&self, pet_id: String) -> Result<(), String> {
        let mut clock = self
            .0
            .lock()
            .map_err(|_| "陪伴计时状态不可用".to_string())?;
        *clock = Some(ActiveCompanion {
            pet_id,
            since: Instant::now(),
        });
        Ok(())
    }
}

pub fn flush_companion(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let _guard = state.lock_io("陪伴状态保存锁不可用")?;
    let runtime = RuntimeStore::locate(app)?;
    let pet_id = runtime.current_pet_id()?;
    let before = if pet_id.is_empty() { None } else { Some(runtime.companion_summary(&pet_id)?.level) };
    app.state::<CompanionClock>().flush_locked(&runtime)?;
    if let Some(before) = before {
        crate::commands::emit_level_up(app, &pet_id, before, &runtime.companion_summary(&pet_id)?);
    }
    Ok(())
}

pub fn quit(app: &AppHandle) -> Result<(), String> {
    flush_companion(app)?;
    app.exit(0);
    Ok(())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExitEvent { request_id: String }

struct PendingExit { id: String, participants: BTreeSet<String>, waiting: BTreeSet<String>, committing: bool }
#[derive(Default)]
struct ExitCoordinator(Mutex<Option<PendingExit>>);
enum ExitResponse { Waiting, Complete, Rejected }

impl ExitCoordinator {
    fn begin(&self, labels: BTreeSet<String>) -> Result<Option<String>, String> {
        let mut pending = self.0.lock().map_err(|_| "退出状态暂不可用".to_string())?;
        if pending.is_some() { return Ok(None); }
        if labels.is_empty() { return Err("没有可确认退出的窗口".into()); }
        let id = Uuid::new_v4().simple().to_string();
        *pending = Some(PendingExit { id: id.clone(), participants: labels.clone(), waiting: labels, committing: false });
        Ok(Some(id))
    }
    fn respond(&self, id: &str, label: &str, ready: bool) -> Result<ExitResponse, String> {
        let mut pending = self.0.lock().map_err(|_| "退出状态暂不可用".to_string())?;
        let current = pending.as_mut().ok_or("退出请求已失效")?;
        if current.id != id || current.committing || !current.participants.contains(label) { return Err("退出请求已失效或已回复".into()); }
        if !ready { *pending = None; return Ok(ExitResponse::Rejected); }
        if !current.waiting.contains(label) { return Err("退出请求已失效或已回复".into()); }
        current.waiting.remove(label);
        if current.waiting.is_empty() { current.committing = true; Ok(ExitResponse::Complete) } else { Ok(ExitResponse::Waiting) }
    }
    fn cancel(&self, id: &str) -> bool {
        let Ok(mut pending) = self.0.lock() else { return false; };
        if pending.as_ref().is_some_and(|item| item.id == id && !item.committing) { *pending = None; true } else { false }
    }
    fn abort_commit(&self, id: &str) {
        if let Ok(mut pending) = self.0.lock() {
            if pending.as_ref().is_some_and(|item| item.id == id && item.committing) { *pending = None; }
        }
    }
}

fn exits() -> &'static ExitCoordinator { static STATE: OnceLock<ExitCoordinator> = OnceLock::new(); STATE.get_or_init(ExitCoordinator::default) }

fn cancel_exit(app: &AppHandle, id: &str, label: &str) {
    let _ = app.emit("cancel-app-exit", ExitEvent { request_id: id.into() });
    let target = if matches!(label, "main" | "chat" | "reminder") { label } else { "main" };
    let _ = windows::show_window(app, target, true);
    let _ = app.emit_to("main", "safe-exit-error", "有未完成的操作或窗口暂未响应，程序没有退出。请处理后重试。");
}

/// 用户退出必须等待每个已创建窗口完成自己的保存和草稿检查。
pub fn request_safe_exit(app: &AppHandle) -> Result<(), String> {
    let labels: BTreeSet<String> = app.webview_windows().keys().cloned().collect();
    let Some(id) = exits().begin(labels.clone())? else { return Ok(()); };
    // 默认 Any 监听会接收每次定向通知；只广播一次，避免重复检查互相取消。
    if app.emit("prepare-app-exit", ExitEvent { request_id: id.clone() }).is_err() {
        exits().cancel(&id); cancel_exit(app, &id, "main"); return Err("窗口暂时无法确认退出，请重试".into());
    }
    let app = app.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(30));
        if exits().cancel(&id) {
            cancel_exit(&app, &id, "main");
            rfd::MessageDialog::new().set_title("桌宠暂未退出")
                .set_description("部分窗口未能完成退出检查，程序和未保存内容仍保留。请检查窗口后重试。")
                .set_level(rfd::MessageLevel::Warning).show();
        }
    });
    Ok(())
}

pub fn respond_safe_exit(app: &AppHandle, id: &str, label: &str, ready: bool) -> Result<(), String> {
    match exits().respond(id, label, ready)? {
        ExitResponse::Waiting => Ok(()),
        ExitResponse::Rejected => { cancel_exit(app, id, label); Ok(()) },
        ExitResponse::Complete => match quit(app) { Ok(()) => Ok(()), Err(error) => { exits().abort_commit(id); cancel_exit(app, id, "main"); Err(error) } },
    }
}

pub fn quit_from_tray(app: &AppHandle) {
    if let Err(message) = request_safe_exit(app) {
        let _ = windows::show_window(app, "main", true);
        let _ = app.emit("runtime-save-error", &message);
        rfd::MessageDialog::new()
            .set_title("蛋黄桌宠暂未退出")
            .set_description(format!(
                "退出检查未能开始：{message}。请处理后重试。"
            ))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn safe_exit_requires_every_window_and_rejects_stale_or_duplicate_responses() {
        let gate = ExitCoordinator::default();
        let labels = BTreeSet::from(["main".to_string(), "chat".to_string()]);
        let id = gate.begin(labels.clone()).unwrap().unwrap();
        assert!(gate.begin(labels).unwrap().is_none());
        assert!(gate.respond("wrong", "main", true).is_err());
        assert!(gate.respond(&id, "pet", true).is_err());
        assert!(matches!(gate.respond(&id, "main", true), Ok(ExitResponse::Waiting)));
        assert!(gate.respond(&id, "main", true).is_err());
        assert!(matches!(gate.respond(&id, "chat", true), Ok(ExitResponse::Complete)));
        assert!(gate.respond(&id, "chat", true).is_err());
        assert!(!gate.cancel(&id));
        assert!(gate.begin(BTreeSet::from(["main".into()])).unwrap().is_none());
        gate.abort_commit(&id);
        assert!(gate.begin(BTreeSet::from(["main".into()])).unwrap().is_some());
    }

    #[test]
    fn safe_exit_rejection_and_timeout_invalidate_old_request() {
        let gate = ExitCoordinator::default();
        let labels = BTreeSet::from(["main".to_string(), "chat".to_string()]);
        let first = gate.begin(labels.clone()).unwrap().unwrap();
        assert!(matches!(gate.respond(&first, "chat", false), Ok(ExitResponse::Rejected)));
        assert!(gate.respond(&first, "main", true).is_err());
        let second = gate.begin(labels.clone()).unwrap().unwrap();
        assert!(!gate.cancel(&first));
        assert!(gate.cancel(&second));
        assert!(gate.respond(&second, "main", true).is_err());
        assert!(gate.begin(labels).unwrap().is_some());
    }

    #[test]
    fn safe_exit_accepted_window_can_revoke_before_commit() {
        let gate = ExitCoordinator::default();
        let id = gate.begin(BTreeSet::from(["main".into(), "chat".into()])).unwrap().unwrap();
        assert!(matches!(gate.respond(&id, "main", true), Ok(ExitResponse::Waiting)));
        assert!(matches!(gate.respond(&id, "main", false), Ok(ExitResponse::Rejected)));
        assert!(gate.respond(&id, "chat", true).is_err());
    }

    #[test]
    fn safe_exit_commit_and_revocation_have_one_atomic_winner() {
        use std::sync::{Arc, Barrier};
        for _ in 0..100 {
            let gate = Arc::new(ExitCoordinator::default());
            let id = gate.begin(BTreeSet::from(["main".into(), "chat".into()])).unwrap().unwrap();
            assert!(matches!(gate.respond(&id, "main", true), Ok(ExitResponse::Waiting)));
            let barrier = Arc::new(Barrier::new(3));
            let (a_gate, a_id, a_barrier) = (gate.clone(), id.clone(), barrier.clone());
            let a = thread::spawn(move || { a_barrier.wait(); a_gate.respond(&a_id, "main", false) });
            let (b_gate, b_id, b_barrier) = (gate.clone(), id.clone(), barrier.clone());
            let b = thread::spawn(move || { b_barrier.wait(); b_gate.respond(&b_id, "chat", true) });
            barrier.wait();
            let (revoked, committed) = (a.join().unwrap(), b.join().unwrap());
            assert!(matches!((&revoked, &committed), (Ok(ExitResponse::Rejected), Err(_)) | (Err(_), Ok(ExitResponse::Complete))));
        }
    }

    #[test]
    fn lock_is_per_directory_released_on_drop_and_alias_wakes_owner() {
        let a_store = RuntimeStore::temp_test("lifecycle-a");
        let b_store = RuntimeStore::temp_test("lifecycle-b");
        let a = a_store.root().to_path_buf();
        let b = b_store.root().to_path_buf();
        let first = acquire(&a).unwrap().unwrap();
        assert!(acquire(&a.join(".")).unwrap().is_none());
        assert!(Uuid::parse_str(fs::read_to_string(a.join(WAKE_FILE)).unwrap().trim()).is_ok());
        let other = acquire(&b).unwrap().unwrap();
        drop(first);
        assert!(acquire(&a).unwrap().is_some());
        drop(other);
        assert!(a.join(LOCK_FILE).exists());
    }

    #[cfg(windows)]
    #[test]
    fn windows_named_event_wakes_waiter_immediately() {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

        let store = RuntimeStore::temp_test("lifecycle-event");
        let dir = store.root().to_path_buf();
        let first = acquire(&dir).unwrap().unwrap();
        let name = wake_event_name(&dir);
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        assert!(!handle.is_null(), "应能创建 Win32 Named Event");
        let raw_handle = handle as usize;
        let waiter = thread::spawn(move || unsafe {
            WaitForSingleObject(raw_handle as windows_sys::Win32::Foundation::HANDLE, 3000)
        });
        thread::sleep(Duration::from_millis(20));
        let started = Instant::now();
        assert!(acquire(&dir).unwrap().is_none());
        let wait_result = waiter.join().unwrap();
        let elapsed = started.elapsed();
        unsafe { let _ = CloseHandle(handle); }
        drop(first);
        assert_eq!(wait_result, WAIT_OBJECT_0);
        assert!(elapsed < Duration::from_secs(1), "Named Event 应在 1 秒内瞬时唤醒，实际耗时 {elapsed:?}");
    }

    #[test]
    fn flush_tail_before_switch_and_exit_is_attributed_once() {
        let store = RuntimeStore::temp_test("lifecycle-clock");
        store.write_value("pet-family.json", &json!({"current_pet_id":"pet-a","pets":[{"id":"pet-a","status":"draft"},{"id":"pet-b","status":"draft"}]})).unwrap();
        store
            .write_value(
                "desktop-pet-settings.json",
                &json!({"current_pet_id":"pet-a"}),
            )
            .unwrap();
        let clock = CompanionClock::default();
        clock.flush_locked(&store).unwrap();
        clock.0.lock().unwrap().as_mut().unwrap().since = Instant::now() - Duration::from_secs(17);
        clock.flush_locked(&store).unwrap();
        let first = store.companion_summary("pet-a").unwrap().total_seconds;
        assert_eq!(first, 17);
        clock.flush_locked(&store).unwrap();
        assert_eq!(
            store.companion_summary("pet-a").unwrap().total_seconds,
            first
        );
        clock.switched_locked("pet-b".into()).unwrap();
        store
            .write_value(
                "desktop-pet-settings.json",
                &json!({"current_pet_id":"pet-b"}),
            )
            .unwrap();
        clock.0.lock().unwrap().as_mut().unwrap().since = Instant::now() - Duration::from_secs(9);
        clock.flush_locked(&store).unwrap();
        assert_eq!(store.companion_summary("pet-a").unwrap().total_seconds, 17);
        assert_eq!(store.companion_summary("pet-b").unwrap().total_seconds, 9);
    }
}
