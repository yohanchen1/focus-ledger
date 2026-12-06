#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod classifier;
mod commands;
mod decrypt;
mod desktop;
mod gogh;
mod ledger;
mod llm;
mod nudge;
mod rpg;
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
            commands::save_project_contract,
            commands::rpg_login_password,
            commands::rpg_bind_token,
            commands::rpg_disconnect,
            commands::rpg_set_day_start,
            commands::rpg_set_alloc_strategy,
            commands::rpg_stat_advice,
            commands::rpg_allocate_stats,
            commands::rpg_cast_spell,
            commands::rpg_score_cloud_task,
            commands::rpg_score_checklist,
            commands::rpg_create_cloud_task,
            commands::rpg_ai_match_today,
            commands::rpg_sync_now,
            commands::rpg_reconcile,
            commands::open_habitica_window,
            commands::reclassify_fallback_blocks,
            commands::export_backup_json,
            commands::export_blocks_csv,
            commands::import_backup_json,
            commands::open_data_dir,
            commands::set_autostart,
            commands::save_nudge_config,
            commands::trigger_nudge_test,
            commands::dismiss_nudge,
        ])
        .run(tauri::generate_context!())
        .expect("Focus Ledger could not start");
}

#[cfg(test)]
mod updater_tests {
    /// Verifies a built installer against its .sig with the same minisign code the
    /// updater plugin uses, so a signing mismatch is caught before it ships.
    #[test]
    fn signed_installer_verifies_against_its_signature() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("Tauri config parses");
        let version = config["version"].as_str().expect("application version");
        let bundle = std::path::Path::new("target/release/bundle/nsis");
        let installer_name = format!("FocusLedger_{version}_x64-setup.exe");
        let installer = bundle.join(&installer_name);
        let signature = bundle.join(format!("{installer_name}.sig"));
        if !installer.is_file() || !signature.is_file() {
            println!("signed bundle {installer_name} is not present; skipping");
            return;
        }
        let bytes = std::fs::read(&installer).unwrap();
        let sig_text = std::fs::read_to_string(&signature).unwrap();
        let sig_decoded = String::from_utf8(
            base64_decode(&sig_text).expect("signature is base64"),
        ).expect("signature decodes to text");
        // The public key is intentionally read from the public Tauri config instead of
        // a maintainer-specific path, so this check is portable and exposes no local data.
        let pub_raw = config["plugins"]["updater"]["pubkey"].as_str().expect("updater public key");
        let pub_decoded = String::from_utf8(
            base64_decode(pub_raw.trim()).expect("pubkey is base64"),
        ).expect("pubkey decodes to text");
        let public_key = minisign_verify::PublicKey::decode(&pub_decoded).expect("public key parses");
        let signature = minisign_verify::Signature::decode(&sig_decoded).expect("signature parses");
        public_key.verify(&bytes, &signature, true).expect("signature matches the installer");
        println!("signature verified for {}", installer.file_name().unwrap().to_string_lossy());
    }

    fn base64_decode(text: &str) -> Option<Vec<u8>> {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut lookup = [255u8; 256];
        for (index, byte) in ALPHABET.iter().enumerate() {
            lookup[*byte as usize] = index as u8;
        }
        let bytes: Vec<u8> = text.bytes().filter(|b| *b != b'=' && *b != b'\n' && *b != b'\r').collect();
        let mut out = Vec::new();
        for chunk in bytes.chunks(4) {
            let mut buffer = 0u32;
            for (index, byte) in chunk.iter().enumerate() {
                let value = lookup[*byte as usize];
                if value == 255 { return None; }
                buffer |= (value as u32) << (18 - 6 * index);
            }
            out.push((buffer >> 16) as u8);
            if chunk.len() > 2 { out.push((buffer >> 8) as u8); }
            if chunk.len() > 3 { out.push(buffer as u8); }
        }
        Some(out)
    }
}
