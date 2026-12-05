#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod classifier;
mod commands;
mod decrypt;
mod desktop;
mod gogh;
mod ledger;
mod llm;
mod wallpaper;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = desktop::open_calendar(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(desktop::setup)
        .on_window_event(desktop::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::log_frontend,
            commands::import_gogh_history,
            commands::save_block,
            commands::update_completed_block,
            commands::delete_block,
            commands::split_block,
            commands::merge_blocks,
            commands::place_pending,
            commands::queue_focus,
            commands::save_preferences,
            commands::save_project,
            commands::delete_project,
            commands::save_time_rules,
            commands::set_semantic_model,
            commands::save_llm_config,
            commands::fetch_llm_info,
            commands::save_style,
            commands::choose_wallpaper,
            commands::clear_wallpaper,
            commands::copy_summary,
            commands::show_calendar,
            commands::show_card,
            commands::focus_card,
            commands::hide_card,
        ])
        .run(tauri::generate_context!())
        .expect("Focus Ledger could not start");
}
