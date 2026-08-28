mod commands;
mod features;
mod models;
mod runtime;
mod windows;

use commands::AppState;
use models::DueReminderPayload;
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
                if let Ok(pet_id) = store.current_pet_id() {
                    let _ = store.add_companion_seconds(&pet_id, 60);
                }
                companion_ticks = 0;
                let _ = app.emit("runtime-changed", ());
            }

            let Ok(due_items) = features::claim_due_reminders(&store) else {
                continue;
            };
            for todo in due_items {
                let payload = DueReminderPayload { todo: todo.clone() };
                let _ = app.emit_to("reminder", "due-reminder", &payload);
                let _ = app.emit_to(
                    "pet",
                    "pet-speech",
                    serde_json::json!({ "text": format!("主人，别忘了：{}", todo.title) }),
                );
                let _ = windows::show_reminder(&app);
                let _ = app.emit("reminders-changed", ());
            }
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
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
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
            commands::send_chat_message,
            commands::list_todos,
            commands::create_todo,
            commands::update_todo,
            commands::set_todo_status,
            commands::set_todo_pinned,
            commands::snooze_todo,
            commands::soft_delete_todo,
            commands::get_reminder_history,
            commands::list_providers,
            commands::update_provider,
            commands::test_provider,
            commands::list_archives,
            commands::list_stories,
            commands::upsert_story,
            commands::show_window,
            commands::hide_window,
            commands::show_panel_page,
            commands::show_chat_window,
            commands::show_reminder_window,
            commands::show_quick_menu,
            commands::set_pet_always_on_top,
            commands::quit_app
        ])
        .run(tauri::generate_context!())
        .expect("蛋黄桌宠启动失败");
}
