mod commands;
mod content;
mod features;
mod memory;
mod models;
mod runtime;
mod windows;

use commands::AppState;
use models::DueReminderBatch;
use runtime::RuntimeStore;
use std::thread;
use std::time::Duration;
use tauri::{Emitter, Manager, WindowEvent};

fn start_background_services(app: tauri::AppHandle) {
    thread::spawn(move || {
        let mut companion_ticks = 0_u8;
        loop {
            thread::sleep(Duration::from_secs(30));
            let Ok(store) = RuntimeStore::locate(&app) else {
                continue;
            };

            companion_ticks = companion_ticks.saturating_add(1);
            if companion_ticks >= 2 {
                let state = app.state::<AppState>();
                if let Ok(_guard) = state.lock_io("陪伴状态写入锁不可用") {
                    if let Ok(pet_id) = store.current_pet_id() {
                        let _ = store.add_companion_seconds(&pet_id, 60);
                    }
                }
                companion_ticks = 0;
                let _ = app.emit("runtime-changed", ());
            }

            let state = app.state::<AppState>();
            let due_items = {
                let Ok(_guard) = state.lock_io("提醒读取锁不可用") else {
                    continue;
                };
                let Ok(items) = features::due_reminders(&store) else {
                    continue;
                };
                items
            };
            let Ok(due_items) = state.sync_due(due_items) else {
                continue;
            };
            if due_items.is_empty() {
                continue;
            }
            if windows::show_reminder(&app).is_err()
                || app
                    .emit_to(
                        "reminder",
                        "due-reminders",
                        DueReminderBatch {
                            items: due_items.clone(),
                        },
                    )
                    .is_err()
            {
                for todo in &due_items {
                    state.release_due(&todo.id);
                }
                continue;
            }
            let _ = app.emit_to(
                "pet",
                "pet-speech",
                serde_json::json!({ "text": format!("主人，别忘了：{}", due_items[0].title) }),
            );
            let _ = app.emit("reminders-changed", ());
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .setup(|app| {
            windows::build_tray(app)?;
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.unminimize();
                let _ = main.show();
                let _ = main.set_focus();
            }
            if let Ok(store) = RuntimeStore::locate(app.handle()) {
                if let Ok(settings) = store.settings_summary() {
                    let _ = windows::restore_pet_window(app.handle(), &settings);
                }
                if let Ok(pet) = store.current_pet_entry() {
                    windows::update_pet_titles(app.handle(), &pet.display_name);
                }
            }
            start_background_services(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "pet" && matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
                let _ = windows::follow_speech_bubble(window.app_handle());
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if window.label() == "reminder" {
                    // 标题栏关闭与页内关闭走同一确认流程，保存失败时保持窗口可见。
                    let _ = window.emit("reminder-close-requested", ());
                    return;
                }
                let _ = windows::hide_window(window.app_handle(), window.label());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_runtime_summary,
            commands::get_pet_manifest,
            commands::get_runtime_asset,
            commands::update_runtime_settings,
            commands::save_pet_position,
            commands::switch_pet,
            commands::update_pet_profile,
            commands::record_pet_interaction,
            commands::play_pet_action,
            commands::speak_pet_phrase,
            commands::get_quick_menu_model,
            commands::get_chat_snapshot,
            commands::list_chat_role_skills,
            commands::set_chat_role_skill,
            commands::get_chat_appearance,
            commands::update_chat_appearance,
            commands::search_knowledge,
            commands::send_chat_message,
            commands::list_todos,
            commands::get_due_reminders,
            commands::create_todo,
            commands::update_todo,
            commands::set_todo_status,
            commands::set_todo_pinned,
            commands::snooze_todo,
            commands::soft_delete_todo,
            commands::restore_todo,
            commands::resolve_due_reminder,
            commands::get_reminder_history,
            commands::list_providers,
            commands::update_provider,
            commands::test_provider,
            commands::test_provider_draft,
            commands::list_archives,
            commands::get_archive_detail,
            commands::get_pet_memory,
            commands::set_pet_memory_enabled,
            commands::extract_pet_memory,
            commands::review_pet_memory,
            commands::update_pet_memory,
            commands::export_pet_memory,
            commands::query_chat_history,
            commands::list_stories,
            commands::upsert_story,
            commands::create_pet_draft,
            commands::discard_pet_draft,
            commands::get_pet_setup_status,
            commands::unlink_pet_reference,
            commands::revert_basic_action_override,
            commands::pick_and_import_assets,
            commands::delete_story,
            commands::create_personal_backup,
            commands::prepare_clean_runtime_template,
            commands::inspect_personal_backup,
            commands::restore_personal_backup,
            commands::reveal_backup_folder,
            commands::show_window,
            commands::hide_window,
            commands::get_window_state,
            commands::set_pet_window_regions,
            commands::show_panel_page,
            commands::show_chat_window,
            commands::show_reminder_window,
            commands::show_butterfly,
            commands::show_quick_menu,
            commands::show_pet_speech,
            commands::place_speech_bubble,
            commands::set_pet_always_on_top,
            commands::quit_app
        ])
        .run(tauri::generate_context!())
        .expect("蛋黄桌宠启动失败");
}
