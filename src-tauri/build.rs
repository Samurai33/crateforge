//! Generates the app's ACL manifest: one `allow-<command>` permission per command listed here.
//! A command registered in `lib.rs` but missing here has no permission and is rejected at runtime;
//! capabilities that reference a permission not listed here fail the build (SECURITY.md §2).

const COMMANDS: &[&str] = &[
    "app_info",
    "library_page",
    "library_suggest",
    "library_import_folder",
    "jobs_list",
    "job_cancel",
    "track_details",
    "track_activity",
    "views_list",
    "views_save",
    "views_delete",
    "track_edit",
    "library_track_ids",
    "tracks_field_summary",
    "tracks_bulk_preview",
    "tracks_bulk_apply",
    "history_list",
    "history_undo",
    "history_redo",
    "player_load",
    "player_toggle",
    "player_seek",
    "player_stop",
    "player_set_volume",
    "waveform_overview",
    "library_check_missing",
    "library_relocate_scan",
    "library_relocate_plan",
    "library_relocate_apply",
    "library_remaps",
    "library_remap_add",
    "library_remap_remove",
    "library_missing_prefix",
    "tags_list",
    "tag_category_create",
    "tag_category_update",
    "tag_category_delete",
    "tag_create",
    "tag_rename",
    "tag_delete",
    "tracks_set_tag",
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))?;
    Ok(())
}
