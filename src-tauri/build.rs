//! Generates the app's ACL manifest: one `allow-<command>` permission per command listed here.
//! A command registered in `lib.rs` but missing here has no permission and is rejected at runtime;
//! capabilities that reference a permission not listed here fail the build (SECURITY.md §2).

const COMMANDS: &[&str] = &[
    "app_info",
    "library_page",
    "library_import_folder",
    "jobs_list",
    "job_cancel",
    "history_list",
    "history_undo",
    "history_redo",
    "player_load",
    "player_toggle",
    "player_seek",
    "player_stop",
    "player_set_volume",
    "waveform_overview",
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))?;
    Ok(())
}
