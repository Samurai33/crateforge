//! CrateForge desktop shell. The only crate that knows about Tauri/IPC (ARCHITECTURE.md §1).
#![forbid(unsafe_code)]

mod art_protocol;
mod backups;
mod cache;
mod cleanup;
mod commands;
mod depth;
mod diagnostics;
mod dupes;
mod events;
mod fixes;
mod health;
mod menu;
mod missing;
mod playlists;
mod recipe;
mod settings;
mod state;
mod sync;
mod tags;

use tauri::Manager as _;
use tauri_specta::{Builder, collect_commands, collect_events};

/// The app's data folder, resolved like Tauri's `app_data_dir()` (for dev CLIs without an app).
#[cfg(feature = "dev-tools")]
pub fn dev_data_dir() -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context as _;
    use std::path::PathBuf;
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .context("HOME not set")
    };
    let base = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .context("APPDATA not set")?
    } else {
        match std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
            Some(p) if p.is_absolute() => p,
            _ => home()?.join(".local/share"),
        }
    };
    Ok(base.join("dev.crateforge.desktop"))
}

/// The app's cache folder, resolved like Tauri's `app_cache_dir()` (for dev CLIs without an app).
#[cfg(feature = "dev-tools")]
pub fn dev_cache_dir() -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context as _;
    use std::path::PathBuf;
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .context("HOME not set")
    };
    let base = if cfg!(target_os = "macos") {
        home()?.join("Library/Caches")
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .context("LOCALAPPDATA not set")?
    } else {
        match std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from) {
            Some(p) if p.is_absolute() => p,
            _ => home()?.join(".cache"),
        }
    };
    Ok(base.join("dev.crateforge.desktop"))
}

/// The art cache the app uses, for dev CLIs (`pnpm import:dev`).
#[cfg(feature = "dev-tools")]
pub fn dev_art_store() -> anyhow::Result<impl cf_scan::import::ArtStore> {
    cache::Cache::new(dev_cache_dir()?)
}

/// Path of the generated TypeScript bindings, relative to `src-tauri/`.
pub const BINDINGS_PATH: &str = "../src/bindings.ts";

/// Single source of truth for every command/event exposed to the UI.
// One line per registered command: the list grows with every feature.
#[allow(clippy::too_many_lines)]
pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::app_info,
            commands::library_page,
            commands::library_suggest,
            commands::library_import_folder,
            commands::library_import_folder_as_playlists,
            commands::jobs_list,
            commands::job_cancel,
            commands::track_details,
            commands::track_activity,
            commands::views_list,
            commands::views_save,
            commands::views_delete,
            commands::track_edit,
            commands::library_track_ids,
            commands::tracks_field_summary,
            commands::tracks_bulk_preview,
            commands::tracks_bulk_apply,
            commands::history_list,
            commands::history_undo,
            commands::history_redo,
            commands::player_load,
            commands::player_toggle,
            commands::player_seek,
            commands::player_stop,
            commands::player_set_volume,
            commands::waveform_overview,
            missing::library_check_missing,
            missing::library_relocate_scan,
            missing::library_relocate_plan,
            missing::library_relocate_apply,
            missing::library_remaps,
            missing::library_remap_add,
            missing::library_remap_remove,
            missing::library_missing_prefix,
            missing::library_outside_roots,
            missing::library_approve_folder,
            tags::tags_list,
            tags::tag_category_create,
            tags::tag_category_update,
            tags::tag_category_delete,
            tags::tag_create,
            tags::tag_rename,
            tags::tag_delete,
            tags::tracks_set_tag,
            playlists::lists_tree,
            playlists::list_create,
            playlists::list_rename,
            playlists::list_save_smart,
            playlists::list_create_with_tracks,
            playlists::list_move,
            playlists::list_delete,
            playlists::list_restore,
            playlists::lists_deleted,
            playlists::lists_purge,
            playlists::list_duplicate,
            playlists::list_freeze,
            playlists::list_add_tracks,
            playlists::list_has_tracks,
            playlists::list_remove_entries,
            playlists::list_move_entries,
            playlists::list_dedupe,
            playlists::list_entries_at,
            playlists::smart_fields,
            playlists::list_rules,
            playlists::list_set_rules,
            playlists::smart_count,
            fixes::fixes_scan,
            fixes::fixes_counts,
            fixes::fixes_preview,
            fixes::fixes_apply,
            fixes::fixes_ignore,
            fixes::fixes_reset_ignores,
            health::health_get,
            health::health_hide,
            health::health_reset,
            health::health_backup_now,
            backups::backups_list,
            backups::backups_create,
            backups::backups_restore,
            backups::backups_delete,
            backups::backups_reveal,
            health::health_delete_empty_playlists,
            cleanup::cleanup_values,
            cleanup::cleanup_rename,
            cleanup::cleanup_lock,
            cleanup::cleanup_locked_count,
            depth::tracks_reloadable_fields,
            depth::fields_set_locked,
            depth::library_query_explain,
            depth::tracks_duration,
            depth::library_type_ahead,
            depth::history_details,
            depth::tag_categories_reorder,
            depth::tags_reorder,
            depth::tracks_reload_tags,
            depth::tracks_reload_result,
            depth::broken_scan,
            depth::broken_report,
            cleanup::cleanup_to_tags,
            recipe::recipe_preview,
            recipe::recipe_apply,
            dupes::dupes_scan,
            dupes::dupes_results,
            dupes::dupes_merge,
            dupes::dupes_ignore,
            dupes::dupes_clear_ignores,
            dupes::tracks_archive,
            dupes::track_reveal,
            sync::sync_open,
            sync::sync_source,
            sync::sync_import_preview,
            sync::sync_import,
            sync::sync_options_get,
            sync::sync_options_set,
            sync::sync_is_running,
            sync::sync_choose_target,
            sync::sync_export_preview,
            sync::sync_export,
            sync::sync_last_report,
            settings::settings_get,
            settings::settings_set,
            settings::settings_pick_app_path,
            settings::settings_clear_app_path,
            diagnostics::diagnostics_save,
            menu::menu_set_labels,
        ])
        .events(collect_events![
            events::JobUpdated,
            events::PlayerChanged,
            events::RelocatePlanReady,
            events::WaveformReady,
            events::MenuAction
        ])
        // The error contract every fallible command uses (ARCHITECTURE.md §3).
        .typ::<cf_core::ApiError>()
}

/// Starts the application.
pub fn run() -> anyhow::Result<()> {
    {
        use tracing_subscriber::{layer::SubscriberExt as _, util::SubscriberInitExt as _};
        let filter =
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
        // The second layer keeps the last log lines for the diagnostic bundle (SYS-10).
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer())
            .with(diagnostics::LogLayer)
            .init();
    }

    cf_tags::init_limits();
    let builder = specta_builder();
    tauri::Builder::default()
        // Rust-side only: no dialog permission is granted to the webview (SECURITY.md §2).
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol(
            art_protocol::SCHEME,
            |ctx, request, responder| {
                art_protocol::handle(&ctx, &request, responder);
            },
        )
        .on_menu_event(menu::on_event)
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            let state = state::AppState::init(app.handle())?;
            app.manage(state);
            menu::install(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
