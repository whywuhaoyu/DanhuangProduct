use crate::models::{PetWindowRegion, SettingsSummary, WindowState};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Position, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub fn ensure_window(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    ensure_window_with_query(app, label, None)
}

fn ensure_window_with_query(app: &AppHandle, label: &str, extra_query: Option<&str>) -> Result<WebviewWindow, String> {
    if let Some(window) = app.get_webview_window(label) {
        return Ok(window);
    }
    let butterfly_url = match extra_query {
        Some(q) if !q.is_empty() => format!("index.html?window=butterfly&{q}"),
        _ => "index.html?window=butterfly".to_string(),
    };
    let builder = match label {
        "chat" => WebviewWindowBuilder::new(app, "chat", WebviewUrl::App("index.html?window=chat".into()))
            .title("和桌宠说说话")
            .decorations(false)
            .inner_size(520.0, 660.0)
            .min_inner_size(420.0, 500.0)
            .center()
            .resizable(true)
            .always_on_top(false)
            .visible(false),
        "reminder" => WebviewWindowBuilder::new(app, "reminder", WebviewUrl::App("index.html?window=reminder".into()))
            .title("桌宠提醒")
            .decorations(false)
            .inner_size(560.0, 620.0)
            .min_inner_size(420.0, 360.0)
            .center()
            .resizable(true)
            .always_on_top(false)
            .visible(false),
        "quick-menu" => WebviewWindowBuilder::new(app, "quick-menu", WebviewUrl::App("index.html?window=quick-menu".into()))
            .title("桌宠快捷菜单")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .inner_size(320.0, 500.0)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .visible(false),
        "butterfly" => WebviewWindowBuilder::new(app, "butterfly", WebviewUrl::App(butterfly_url.into()))
            .title("追逐目标")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .inner_size(96.0, 96.0)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .resizable(false)
            .visible(false),
        _ => return Err(format!("窗口不存在: {label}")),
    };
    builder.build().map_err(|err| format!("无法按需创建窗口 {label}: {err}"))
}

pub fn show_window(app: &AppHandle, label: &str, focus: bool) -> Result<(), String> {
    let window = ensure_window(app, label)?;
    if label == "pet" { recover_pet_position(app)?; }
    window.unminimize().map_err(|err| err.to_string())?;
    window.show().map_err(|err| err.to_string())?;
    if label == "pet" { app.emit_to("pet", "pet-shown", ()).map_err(|err| err.to_string())?; }
    if focus {
        window.set_focus().map_err(|err| err.to_string())?;
    }
    emit_window_state(app)?;
    Ok(())
}

pub fn hide_window(app: &AppHandle, label: &str) -> Result<(), String> {
    let Some(window) = app.get_webview_window(label) else {
        return Ok(());
    };
    window.hide().map_err(|err| err.to_string())?;
    if label == "pet" {
        if let Some(speech) = app.get_webview_window("speech") { let _ = speech.hide(); }
        if let Some(butterfly) = app.get_webview_window("butterfly") {
            let _ = butterfly.hide();
        }
        if let Some(menu) = app.get_webview_window("quick-menu") {
            let _ = menu.hide();
        }
    }
    emit_window_state(app)
}

pub fn set_pet_window_regions(
    app: &AppHandle,
    regions: Vec<PetWindowRegion>,
) -> Result<(), String> {
    if regions.len() > 8192
        || regions.iter().any(|region| {
            region.x < 0
                || region.y < 0
                || region.width <= 0
                || region.height <= 0
                || region.x.saturating_add(region.width) > 16_384
                || region.y.saturating_add(region.height) > 16_384
        })
    {
        return Err("宠物交互范围不正确".to_string());
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Gdi::{
            CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR,
        };
        let window = app.get_webview_window("pet").ok_or("桌宠窗口不可用")?;
        let hwnd = window.hwnd().map_err(|_| "桌宠窗口不可用")?;
        // 合并各个可见块，透明间隙不属于原生窗口，鼠标可直接到达下层应用。
        unsafe {
            let combined = CreateRectRgn(0, 0, 0, 0);
            if combined.is_null() {
                return Err("无法设置宠物交互范围".to_string());
            }
            for region in regions {
                let part = CreateRectRgn(
                    region.x,
                    region.y,
                    region.x + region.width,
                    region.y + region.height,
                );
                if part.is_null() {
                    DeleteObject(combined);
                    return Err("无法设置宠物交互范围".to_string());
                }
                let result = CombineRgn(combined, combined, part, RGN_OR);
                DeleteObject(part);
                if result == 0 {
                    DeleteObject(combined);
                    return Err("无法设置宠物交互范围".to_string());
                }
            }
            if SetWindowRgn(hwnd.0 as _, combined, 1) == 0 {
                DeleteObject(combined);
                return Err("无法设置宠物交互范围".to_string());
            }
            // SetWindowRgn 成功后由系统持有并释放 combined。
        }
    }
    #[cfg(not(windows))]
    let _ = (app, regions);
    Ok(())
}

#[cfg(windows)]
pub async fn place_dragged_pet(
    window: tauri::WebviewWindow,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let width = i32::try_from(width).map_err(|_| "桌宠窗口宽度无效")?;
    let height = i32::try_from(height).map_err(|_| "桌宠窗口高度无效")?;
    if width == 0 || height == 0 || x.checked_add(width).is_none() || y.checked_add(height).is_none() {
        return Err("桌宠窗口拖动范围无效".to_string());
    }
    let (result, mut response) = tauri::async_runtime::channel(1);
    let pet = window.clone();
    window
        .run_on_main_thread(move || {
            let placement = pet
                .hwnd()
                .map_err(|_| "桌宠窗口不可用".to_string())
                .and_then(|hwnd| win_drag::place(hwnd.0 as _, x, y, width, height));
            let _ = result.try_send(placement);
        })
        .map_err(|_| "无法提交桌宠窗口位置".to_string())?;
    response.recv().await.ok_or_else(|| "桌宠窗口未完成定位".to_string())?
}

#[cfg(windows)]
mod win_drag {
    use std::cell::Cell;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, WINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        WM_DPICHANGED, WM_NCDESTROY, WM_WINDOWPOSCHANGING,
    };

    const SUBCLASS_ID: usize = 1;

    #[derive(Clone, Copy)]
    struct Placement {
        hwnd: HWND,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        during_dpi_change: bool,
    }

    thread_local! {
        static ACTIVE_PLACEMENT: Cell<Option<Placement>> = const { Cell::new(None) };
    }

    pub(super) fn place(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) -> Result<(), String> {
        unsafe {
            if SetWindowSubclass(hwnd, Some(preserve_drag_rect), SUBCLASS_ID, 0) == 0 {
                return Err("无法准备桌宠窗口的跨屏定位".to_string());
            }

            let placement = Placement { hwnd, x, y, width, height, during_dpi_change: false };
            let previous = ACTIVE_PLACEMENT.replace(Some(placement));
            let moved = SetWindowPos(hwnd, null_mut(), x, y, width, height, SWP_NOACTIVATE | SWP_NOZORDER);
            ACTIVE_PLACEMENT.set(previous);
            RemoveWindowSubclass(hwnd, Some(preserve_drag_rect), SUBCLASS_ID);
            if moved == 0 {
                return Err("无法更新桌宠窗口的拖动位置".to_string());
            }
            Ok(())
        }
    }

    unsafe extern "system" fn preserve_drag_rect(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        subclass_id: usize,
        _context: usize,
    ) -> LRESULT {
        let placement = ACTIVE_PLACEMENT.get().filter(|placement| placement.hwnd == hwnd);
        if let Some(mut placement) = placement {
            if message == WM_DPICHANGED {
                // 让 Tao 正常通知新的 DPI，只修正其在这次 DPI 回调内提交的窗口矩形。
                placement.during_dpi_change = true;
                let previous = ACTIVE_PLACEMENT.replace(Some(placement));
                let result = DefSubclassProc(hwnd, message, wparam, lparam);
                ACTIVE_PLACEMENT.set(previous);
                return result;
            }
            if message == WM_WINDOWPOSCHANGING && placement.during_dpi_change && lparam != 0 {
                let rect = &mut *(lparam as *mut WINDOWPOS);
                if rect.flags & (SWP_NOMOVE | SWP_NOSIZE) == 0 {
                    rect.x = placement.x;
                    rect.y = placement.y;
                    rect.cx = placement.width;
                    rect.cy = placement.height;
                }
            }
        }
        if message == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(preserve_drag_rect), subclass_id);
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

pub fn window_state(app: &AppHandle) -> WindowState {
    WindowState {
        pet_visible: is_visible(app, "pet"),
        panel_visible: is_visible(app, "main"),
        chat_visible: is_visible(app, "chat"),
        reminder_visible: is_visible(app, "reminder"),
    }
}

pub fn emit_window_state(app: &AppHandle) -> Result<(), String> {
    app.emit("window-state-changed", window_state(app))
        .map_err(|err| err.to_string())
}

fn is_visible(app: &AppHandle, label: &str) -> bool {
    app.get_webview_window(label)
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false)
}

pub fn show_panel_page(app: &AppHandle, page: &str) -> Result<(), String> {
    show_window(app, "main", true)?;
    app.emit_to("main", "navigate-page", page)
        .map_err(|err| err.to_string())
}

pub fn show_chat(app: &AppHandle) -> Result<(), String> {
    show_window(app, "chat", true)
}

pub fn show_reminder(app: &AppHandle) -> Result<(), String> {
    show_window(app, "reminder", true)
}

pub fn show_butterfly(app: &AppHandle, direction: &str) -> Result<(), String> {
    let pet = app
        .get_webview_window("pet")
        .ok_or_else(|| "桌宠窗口不可用".to_string())?;
    let right = direction != "left";
    let dir_label = if right { "right" } else { "left" };
    let butterfly = ensure_window_with_query(app, "butterfly", Some(&format!("dir={dir_label}")))?;
    let pet_position = pet
        .outer_position()
        .map_err(|_| "无法读取桌宠位置".to_string())?;
    let pet_size = pet
        .outer_size()
        .map_err(|_| "无法读取桌宠大小".to_string())?;
    let butterfly_size = butterfly
        .outer_size()
        .map_err(|_| "无法读取蝴蝶窗口大小".to_string())?;
    let x = if right {
        pet_position.x + pet_size.width as i32 - butterfly_size.width as i32 - 20
    } else {
        pet_position.x + 20
    };
    let y = pet_position.y + 34;
    butterfly
        .set_shadow(false)
        .map_err(|_| "无法准备蝴蝶窗口".to_string())?;
    butterfly
        .set_ignore_cursor_events(true)
        .map_err(|_| "无法准备蝴蝶窗口".to_string())?;
    butterfly
        .set_position(Position::Physical(PhysicalPosition::new(x, y)))
        .map_err(|_| "无法放置蝴蝶窗口".to_string())?;
    butterfly
        .show()
        .map_err(|_| "无法显示蝴蝶窗口".to_string())?;
    app.emit_to(
        "butterfly",
        "butterfly-chase",
        serde_json::json!({ "direction": if right { "right" } else { "left" } }),
    )
    .map_err(|_| "无法启动追蝴蝶动作".to_string())
}

#[cfg(windows)]
fn physical_cursor_pos() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut pt) } != 0 {
        Some((pt.x, pt.y))
    } else {
        None
    }
}

#[cfg(not(windows))]
fn physical_cursor_pos() -> Option<(i32, i32)> {
    None
}

pub fn show_quick_menu(app: &AppHandle, screen_x: i32, screen_y: i32) -> Result<(), String> {
    let menu = ensure_window(app, "quick-menu")?;
    let pet = app
        .get_webview_window("pet")
        .ok_or_else(|| "窗口不存在: pet".to_string())?;
    menu.set_shadow(false).map_err(|err| err.to_string())?;
    let menu_size = menu.outer_size().map_err(|err| err.to_string())?;
    let monitors = pet.available_monitors().map_err(|err| err.to_string())?;
    // Windows 下使用 Win32 GetCursorPos 获取真实物理指针坐标，彻底根治 125%/150% DPI 缩放错位。
    let (anchor_x, anchor_y) = physical_cursor_pos().unwrap_or((screen_x, screen_y));
    let target_monitor = monitors.iter().find(|monitor| {
        let position = monitor.position();
        let size = monitor.size();
        anchor_x >= position.x
            && anchor_x < position.x + size.width as i32
            && anchor_y >= position.y
            && anchor_y < position.y + size.height as i32
    }).or_else(|| monitors.first());

    let (mut x, mut y) = (anchor_x + 10, anchor_y + 10);
    if let Some(monitor) = target_monitor {
        let area = monitor.work_area();
        let max_x = area.position.x + area.size.width as i32 - menu_size.width as i32 - 8;
        let max_y = area.position.y + area.size.height as i32 - menu_size.height as i32 - 8;
        if x > max_x {
            x = anchor_x - menu_size.width as i32 - 10;
        }
        if y > max_y {
            y = anchor_y - menu_size.height as i32 - 10;
        }
        x = x.clamp(area.position.x + 8, max_x.max(area.position.x + 8));
        y = y.clamp(area.position.y + 8, max_y.max(area.position.y + 8));
    }

    menu.set_position(Position::Physical(PhysicalPosition::new(x, y)))
        .map_err(|err| err.to_string())?;
    menu.show().map_err(|err| err.to_string())?;
    menu.set_focus().map_err(|err| err.to_string())
}

pub fn set_pet_always_on_top(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let window = app
        .get_webview_window("pet")
        .ok_or_else(|| "窗口不存在: pet".to_string())?;
    window.set_always_on_top(enabled).map_err(|err| err.to_string())?;
    if let Some(speech) = app.get_webview_window("speech") {
        speech.set_always_on_top(enabled).map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn restore_pet_window(app: &AppHandle, settings: &SettingsSummary) -> Result<(), String> {
    let window = app
        .get_webview_window("pet")
        .ok_or_else(|| "窗口不存在: pet".to_string())?;
    window.set_shadow(false).map_err(|err| err.to_string())?;
    window
        .set_decorations(false)
        .map_err(|err| err.to_string())?;
    set_pet_always_on_top(app, settings.always_on_top)?;
    if let (Some(x), Some(y)) = (settings.position_x, settings.position_y) {
        window
            .set_position(Position::Physical(PhysicalPosition::new(x, y)))
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn update_pet_titles(app: &AppHandle, pet_name: &str) {
    if let Some(window) = app.get_webview_window("pet") {
        let _ = window.set_title(&format!("{pet_name}桌宠"));
    }
    if let Some(window) = app.get_webview_window("chat") {
        let _ = window.set_title(&format!("和{pet_name}说说话"));
    }
}

pub fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_panel = MenuItem::with_id(app, "show-panel", "打开控制面板", true, None::<&str>)?;
    let show_chat_item = MenuItem::with_id(app, "show-chat", "和伙伴说说话", true, None::<&str>)?;
    let toggle_pet = MenuItem::with_id(app, "toggle-pet", "显示 / 隐藏桌宠", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "安全退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_panel, &show_chat_item, &toggle_pet, &quit])?;
    let icon = app.default_window_icon().cloned();

    let mut builder = TrayIconBuilder::new()
        .tooltip("桌面陪伴伙伴")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = show_window(tray.app_handle(), "main", true);
            }
        })
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show-panel" => {
                let _ = show_window(app, "main", true);
            }
            "show-chat" => {
                let _ = show_chat(app);
            }
            "toggle-pet" => {
                let visible = app
                    .get_webview_window("pet")
                    .and_then(|w| w.is_visible().ok())
                    .unwrap_or(false);
                if visible {
                    let _ = hide_window(app, "pet");
                } else {
                    let _ = show_window(app, "pet", false);
                }
            }
            "quit" => crate::lifecycle::quit_from_tray(app),
            _ => {}
        });
    if let Some(icon) = icon {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}

// All placement uses physical coordinates so negative monitor origins and DPI stay consistent.
pub fn recover_pet_position(app: &AppHandle) -> Result<(), String> {
    let pet = app.get_webview_window("pet").ok_or("桌宠窗口不可用")?;
    let position = pet.outer_position().map_err(|e| e.to_string())?;
    let size = pet.outer_size().map_err(|e| e.to_string())?;
    let monitors = pet.available_monitors().map_err(|e| e.to_string())?;
    let monitor = monitors.iter().find(|m| {
        let a = m.work_area();
        position.x + size.width as i32 > a.position.x && position.x < a.position.x + a.size.width as i32
            && position.y + size.height as i32 > a.position.y && position.y < a.position.y + a.size.height as i32
    }).or_else(|| monitors.first());
    if let Some(monitor) = monitor {
        let area = monitor.work_area();
        let x = position.x.clamp(area.position.x, (area.position.x + area.size.width as i32 - size.width as i32).max(area.position.x));
        let y = position.y.clamp(area.position.y, (area.position.y + area.size.height as i32 - size.height as i32).max(area.position.y));
        pet.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn follow_speech_bubble(app: &AppHandle) -> Result<(), String> {
    if app.get_webview_window("speech").and_then(|w| w.is_visible().ok()).unwrap_or(false) {
        position_speech_bubble(app)?;
    }
    Ok(())
}

pub fn position_speech_bubble(app: &AppHandle) -> Result<(), String> {
    let pet = app.get_webview_window("pet").ok_or("桌宠窗口不可用")?;
    let bubble = app.get_webview_window("speech").ok_or("气泡窗口不可用")?;
    let position = pet.outer_position().map_err(|e| e.to_string())?;
    let size = pet.outer_size().map_err(|e| e.to_string())?;
    let bubble_size = bubble.outer_size().map_err(|e| e.to_string())?;
    let monitor = pet.current_monitor().map_err(|e| e.to_string())?.ok_or("显示器不可用")?;
    let area = monitor.work_area();
    let gap = (1.0 * pet.scale_factor().map_err(|e| e.to_string())?).round() as i32;
    let x = (position.x + (size.width as i32 - bubble_size.width as i32) / 2)
        .clamp(area.position.x, (area.position.x + area.size.width as i32 - bubble_size.width as i32).max(area.position.x));
    let above = position.y - bubble_size.height as i32 - gap;
    let below = above < area.position.y;
    let y = if below { position.y + size.height as i32 + gap } else { above };
    let y = y.clamp(area.position.y, (area.position.y + area.size.height as i32 - bubble_size.height as i32).max(area.position.y));
    bubble.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    bubble.emit("speech-placement", below).map_err(|e| e.to_string())?;
    Ok(())
}
