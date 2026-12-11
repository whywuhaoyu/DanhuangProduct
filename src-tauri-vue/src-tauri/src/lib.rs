mod commands;
mod appearance;
mod ollama_setup;
mod ai_tools;
mod ai_config_autosave;
mod content;
mod data_tools;
mod features;
mod generation;
mod pet_maker;
mod lifecycle;
mod memory;
mod materials_tools;
mod models;
mod runtime;
mod story_tools;
mod share_package;
mod starter_pet;
mod macos_build;
mod windows;

use commands::AppState;
use models::DueReminderBatch;
use runtime::RuntimeStore;
use std::thread;
use std::time::Duration;
use tauri::{Emitter, Manager, WindowEvent};

fn start_background_services(app: tauri::AppHandle) {
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(30));
            let Ok(store) = RuntimeStore::locate(&app) else {
                continue;
            };

            if lifecycle::flush_companion(&app).is_ok() {
                let _ = app.emit("companion-tick", ());
            }

            let state = app.state::<AppState>();
            let due_items = {
                let Ok(_guard) = state.lock_io("提醒读取锁不可用") else {
                    continue;
                };
                let Ok(items) = state.sync_due(&store) else {
                    continue;
                };
                items
            };
            let Some(head) = due_items.first() else {
                continue;
            };
            let notice_id = head.notice_id.clone();
            let (visible, minimized) = match app.get_webview_window("reminder") {
                Some(window) => match (window.is_visible(), window.is_minimized()) {
                    (Ok(v), Ok(m)) => (v, m),
                    _ => continue,
                },
                None => (false, false),
            };
            let (due_items, should_show) = {
                let Ok(_guard) = state.lock_io("提醒展示锁不可用") else { continue; };
                // 可见性读取期间可能完成、编辑或恢复数据：先重核当前 notice，再决定是否展示。
                let Ok(items) = state.sync_due(&store) else { continue; };
                if items.first().is_none_or(|item| item.notice_id != notice_id) { continue; }
                let Ok(should_show) = state.reminder_should_show(&notice_id, visible, minimized) else { continue; };
                (items, should_show)
            };
            // 窗口调用不持 IO 锁；冷却内只同步队列，不每 30 秒重新抢焦点。
            // 已送达未 ACK 且意外隐藏时可补展示；用户主动最小化不会被强行还原。
            if should_show && windows::show_reminder(&app).is_err() {
                continue;
            }
            if app.emit_to("reminder", "due-reminders", DueReminderBatch { items: due_items }).is_err() {
                continue; // 投递失败保留原 notice，下一轮重试。
            }
            if let Ok(_guard) = state.lock_io("提醒投递锁不可用") {
                let _ = state.mark_reminder_delivered(&notice_id);
            };
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .manage(lifecycle::CompanionClock::default())
        .setup(|app| {
            let runtime = RuntimeStore::locate(app.handle())?;
            let Some(instance) = lifecycle::acquire(runtime.root())? else {
                if let Some(main) = app.get_webview_window("main") { let _ = main.hide(); }
                app.handle().exit(0);
                return Ok(());
            };
            app.manage(instance);
            app.state::<lifecycle::CompanionClock>().flush_locked(&runtime)?;
            lifecycle::watch_wake(app.handle().clone(), runtime.root().to_path_buf());
            windows::build_tray(app)?;
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.unminimize();
                let _ = main.show();
                let _ = main.set_focus();
            }
            if let Ok(store) = RuntimeStore::locate(app.handle()) {
                if let Ok(settings) = store.settings_summary() {
                    let _ = windows::restore_pet_window(app.handle(), &settings);
                    let _ = appearance::apply_panel_pinned(app.handle(), &settings);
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
            share_package::get_share_package_options,
            share_package::prepare_share_package,
            share_package::confirm_share_package,
            share_package::cancel_share_package,
            share_package::export_share_package,
            starter_pet::install_starter_pet,
            data_tools::get_data_workspace,
            data_tools::export_pet_data,
            data_tools::inspect_configuration_import,
            data_tools::prepare_pet_data_change,
            data_tools::confirm_pet_data_change,
            data_tools::commit_pet_data_change,
            data_tools::cancel_pet_data_change,
            ai_tools::get_pet_role,
            ai_tools::update_pet_role,
            ai_tools::get_ai_tools_status,
            ai_tools::update_ai_companion_preferences,
            ai_tools::query_ai_quota,
            ai_tools::probe_ai_model,
            ai_tools::open_ai_console,
            ai_tools::companion_speech,
            ai_tools::plan_pet_materials,
            ai_tools::list_ai_resources,
            ai_tools::open_ai_resource,
            ai_tools::list_provider_models,
            story_tools::get_story_workspace,
            story_tools::save_story_context,
            story_tools::generate_local_story_context,
            story_tools::save_story_background,
            story_tools::choose_story_assets,
            story_tools::import_story_drop,
            story_tools::prepare_story_generation,
            story_tools::confirm_story_generation,
            story_tools::cancel_story_generation,
            story_tools::generate_story_context,
            commands::preview_reminder,
            appearance::get_chat_background_editor,
            appearance::choose_chat_background,
            appearance::save_chat_background_editor,
            appearance::choose_appearance_directory,
            appearance::choose_panel_background,
            ollama_setup::check_local_ollama,
            ollama_setup::start_local_ollama,
            ai_config_autosave::patch_ai_provider,
            ai_config_autosave::patch_ai_companion_preferences,
            ai_config_autosave::commit_ai_provider_explicit,
            ai_config_autosave::get_ai_provider_defaults,
            generation::patch_generation_preferences,
            generation::save_generation_key_checked,
            generation::get_generation_defaults,
            appearance::preview_speech_appearance,
            appearance::cancel_speech_appearance_preview,
            materials_tools::select_material_candidates,
            materials_tools::prepare_material_candidates,
            materials_tools::preview_action_normalization,
            materials_tools::commit_material_candidates,
            materials_tools::discard_material_candidates,
            materials_tools::unlink_pet_identity,
            materials_tools::unlink_draft_action,
            materials_tools::get_pet_contact_sheet,
            materials_tools::export_pet_contact_sheet,
            generation::generation_status,
            generation::get_generation_preferences,
            generation::save_generation_preferences,
            generation::save_generation_key,
            generation::clear_generation_key,
            generation::choose_generation_reference,
            generation::prepare_material_generation,
            generation::confirm_material_generation,
            generation::generate_material,
            generation::probe_cloud_capability,
            generation::preview_generated_material,
            generation::discard_generation_preview,
            generation::import_generated_material,
            pet_maker::prepare_pet_maker,
            pet_maker::get_pet_maker,
            pet_maker::list_pet_makers,
            pet_maker::plan_pet_maker_job,
            pet_maker::update_pet_maker_steps,
            pet_maker::confirm_pet_maker,
            pet_maker::confirm_pet_maker_scope,
            pet_maker::run_pet_maker,
            pet_maker::accept_pet_maker_identity,
            pet_maker::retry_pet_maker_step,
            pet_maker::stop_pet_maker,
            pet_maker::commit_pet_maker,
            macos_build::get_macos_build_options,
            macos_build::save_macos_build_config,
            macos_build::prepare_macos_build,
            macos_build::confirm_macos_build,
            macos_build::cancel_macos_build,
            macos_build::export_macos_build,
            commands::get_runtime_summary,
            commands::get_default_settings,
            commands::get_pet_manifest,
            commands::get_runtime_asset,
            commands::update_runtime_settings,
            commands::save_pet_position,
            commands::switch_pet,
            commands::update_pet_profile,
            commands::record_pet_interaction,
            commands::play_pet_action,
            commands::control_pet_motion,
            commands::hide_pet_speech,
            commands::speak_pet_phrase,
            commands::get_quick_menu_model,
            commands::get_chat_snapshot,
            commands::list_chat_role_skills,
            commands::set_chat_role_skill,
            commands::get_chat_appearance,
            commands::update_chat_appearance,
            commands::search_knowledge,
            commands::send_chat_message,
            commands::send_chat_message_stream,
            commands::cancel_chat_stream,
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
            commands::ack_reminder_presented,
            commands::open_reminder_details,
            commands::confirm_reminder_details_opened,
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
            commands::create_pet_memory,
            commands::delete_pet_memory,
            commands::reveal_export_folder,
            commands::export_pet_memory,
            commands::query_chat_history,
            commands::list_stories,
            commands::upsert_story,
            commands::create_pet_draft,
            commands::discard_pet_draft,
            commands::get_pet_setup_status,
            commands::unlink_pet_reference,
            commands::revert_basic_action_override,
            commands::unlink_extension_action,
            commands::pick_and_import_assets,
            commands::delete_story,
            commands::create_personal_backup,
            commands::prepare_clean_runtime_template,
            commands::inspect_personal_backup,
            commands::confirm_personal_backup_restore,
            commands::cancel_personal_backup_restore,
            commands::restore_personal_backup,
            commands::reveal_backup_folder,
            commands::show_window,
            commands::hide_window,
            commands::get_window_state,
            commands::set_pet_window_regions,
            commands::place_dragged_pet,
            commands::show_panel_page,
            commands::show_chat_window,
            commands::show_reminder_window,
            commands::show_butterfly,
            commands::show_quick_menu,
            commands::show_pet_speech,
            commands::confirm_auto_talk,
            commands::place_speech_bubble,
            commands::set_pet_always_on_top,
            commands::quit_app,
            commands::request_safe_exit,
            commands::respond_safe_exit
        ])
        .run(tauri::generate_context!())
        .expect("蛋黄桌宠启动失败");
}
