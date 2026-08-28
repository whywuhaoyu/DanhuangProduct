use crate::models::SettingsSummary;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Position};

pub fn show_window(app: &AppHandle, label: &str, focus: bool) -> Result<(), String> {
    let window = app
        .get_webview_window(label)
        .ok_or_else(|| format!("窗口不存在: {label}"))?;
    window.show().map_err(|err| err.to_string())?;
    if focus {
        window.set_focus().map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn hide_window(app: &AppHandle, label: &str) -> Result<(), String> {
    let window = app
        .get_webview_window(label)
        .ok_or_else(|| format!("窗口不存在: {label}"))?;
    window.hide().map_err(|err| err.to_string())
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

pub fn show_quick_menu(app: &AppHandle, screen_x: i32, screen_y: i32) -> Result<(), String> {
    let menu = app
        .get_webview_window("quick-menu")
        .ok_or_else(|| "窗口不存在: quick-menu".to_string())?;
    let pet = app
        .get_webview_window("pet")
        .ok_or_else(|| "窗口不存在: pet".to_string())?;
    menu.set_shadow(false).map_err(|err| err.to_string())?;
    let menu_size = menu.outer_size().map_err(|err| err.to_string())?;
    let monitors = pet.available_monitors().map_err(|err| err.to_string())?;
    let target_monitor = monitors.iter().find(|monitor| {
        let position = monitor.position();
        let size = monitor.size();
        screen_x >= position.x
            && screen_x < position.x + size.width as i32
            && screen_y >= position.y
            && screen_y < position.y + size.height as i32
    });

    let (mut x, mut y) = (screen_x + 10, screen_y + 10);
    if let Some(monitor) = target_monitor {
        let position = monitor.position();
        let size = monitor.size();
        let max_x = position.x + size.width as i32 - menu_size.width as i32 - 8;
        let max_y = position.y + size.height as i32 - menu_size.height as i32 - 8;
        x = x.clamp(position.x + 8, max_x.max(position.x + 8));
        y = y.clamp(position.y + 8, max_y.max(position.y + 8));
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
    window
        .set_always_on_top(enabled)
        .map_err(|err| err.to_string())
}

pub fn restore_pet_window(app: &AppHandle, settings: &SettingsSummary) -> Result<(), String> {
    let window = app
        .get_webview_window("pet")
        .ok_or_else(|| "窗口不存在: pet".to_string())?;
    window.set_shadow(false).map_err(|err| err.to_string())?;
    window
        .set_always_on_top(settings.always_on_top)
        .map_err(|err| err.to_string())?;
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
    let show_chat_item = MenuItem::with_id(app, "show-chat", "和桌宠说说话", true, None::<&str>)?;
    let show_pet = MenuItem::with_id(app, "show-pet", "显示桌宠", true, None::<&str>)?;
    let hide_pet = MenuItem::with_id(app, "hide-pet", "隐藏桌宠", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出蛋黄桌宠", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&show_panel, &show_chat_item, &show_pet, &hide_pet, &quit],
    )?;
    let icon = app.default_window_icon().cloned();

    let mut builder = TrayIconBuilder::new()
        .tooltip("蛋黄桌宠")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show-panel" => {
                let _ = show_window(app, "main", true);
            }
            "show-chat" => {
                let _ = show_chat(app);
            }
            "show-pet" => {
                let _ = show_window(app, "pet", false);
            }
            "hide-pet" => {
                let _ = hide_window(app, "pet");
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = icon {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}
