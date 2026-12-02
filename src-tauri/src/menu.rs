//! Native menu bar (SYS-09, UX.md §3). Custom items carry ids equal to command-palette action
//! ids; clicking one emits the typed `MenuAction` event and the UI runs that action. Texts start
//! in English and are replaced by `menu_set_labels` once the UI knows its language.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::{
    collections::BTreeMap,
    sync::{Mutex, PoisonError},
};

use cf_core::{ApiError, ErrorCode};
use serde::Deserialize;
use specta::Type;
use tauri::{
    AppHandle, Manager as _, State, Wry,
    menu::{IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};
use tauri_specta::Event as _;

use crate::events::MenuAction;

const MAX_LABEL: usize = 64;

/// Every id the UI may relabel, with its English default. Item ids are palette action ids.
const LABELS: &[(&str, &str)] = &[
    ("menu-file", "File"),
    ("menu-edit", "Edit"),
    ("menu-library", "Library"),
    ("menu-view", "View"),
    ("menu-go", "Go"),
    ("menu-backup", "Backup"),
    ("menu-window", "Window"),
    ("menu-help", "Help"),
    ("import", "Import Folder…"),
    ("import-folder-as-playlists", "Import Folder as Playlists…"),
    ("sync-import", "Import from a DJ App…"),
    ("sync-export", "Export to a DJ App…"),
    ("undo", "Undo Library Change"),
    ("redo", "Redo Library Change"),
    ("find-replace", "Find & Replace…"),
    ("recipe", "Edit Recipe…"),
    ("check-missing", "Check Missing Files"),
    ("relocate", "Relocate…"),
    ("remap", "Drive Remap…"),
    ("duplicates", "Find Duplicates"),
    ("quick-fixes", "Quick Fixes"),
    ("genres", "Genres"),
    ("artists", "Artists"),
    ("archive", "Archive"),
    ("inspector", "Toggle Inspector"),
    ("theme-system", "Theme: System"),
    ("theme-dark", "Theme: Dark"),
    ("theme-light", "Theme: Light"),
    ("zoom-in", "Zoom In"),
    ("zoom-out", "Zoom Out"),
    ("zoom-reset", "Actual Size"),
    ("reload-tags", "Reload Tags from File…"),
    ("lock-fields", "Lock Fields…"),
    ("broken", "Find Broken Tracks"),
    ("custom-tags", "Custom Tags"),
    ("home", "Home"),
    ("library", "Library"),
    ("sync", "Sync"),
    ("settings", "Settings…"),
    ("backup-now", "Back Up Now"),
    ("backups", "Backups…"),
    ("diagnostics", "Save Diagnostic Bundle…"),
    ("shortcuts-help", "Keyboard Shortcuts"),
];

/// Texts the UI set; missing ids use the English default.
#[derive(Debug, Default)]
pub(crate) struct MenuLabels(Mutex<BTreeMap<String, String>>);

#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MenuLabel {
    pub id: String,
    pub label: String,
}

type Items = Vec<Box<dyn IsMenuItem<Wry>>>;

struct Builder<'a> {
    app: &'a AppHandle,
    labels: &'a BTreeMap<String, String>,
}

impl Builder<'_> {
    fn text(&self, id: &str) -> String {
        self.labels
            .get(id)
            .cloned()
            .or_else(|| {
                LABELS
                    .iter()
                    .find(|(k, _)| *k == id)
                    .map(|(_, v)| (*v).to_owned())
            })
            .unwrap_or_else(|| id.to_owned())
    }

    /// A custom item. No accelerator on purpose: the webview already handles the shortcuts, and
    /// a native accelerator would take the keys away from text fields (UX.md §3).
    fn item(&self, id: &str) -> tauri::Result<Box<dyn IsMenuItem<Wry>>> {
        Ok(Box::new(MenuItem::with_id(
            self.app,
            id,
            self.text(id),
            true,
            None::<&str>,
        )?))
    }

    fn items(&self, ids: &[&str]) -> tauri::Result<Items> {
        ids.iter().map(|id| self.item(id)).collect()
    }

    fn sep(&self) -> tauri::Result<Box<dyn IsMenuItem<Wry>>> {
        Ok(Box::new(PredefinedMenuItem::separator(self.app)?))
    }

    fn submenu(&self, id: &str, items: &Items) -> tauri::Result<Box<dyn IsMenuItem<Wry>>> {
        let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(AsRef::as_ref).collect();
        Ok(Box::new(Submenu::with_id_and_items(
            self.app,
            id,
            self.text(id),
            true,
            &refs,
        )?))
    }
}

fn build(app: &AppHandle, labels: &BTreeMap<String, String>) -> tauri::Result<Menu<Wry>> {
    let b = Builder { app, labels };
    let mac = cfg!(target_os = "macos");
    let mut top: Items = Vec::new();

    if mac {
        let app_items: Items = vec![
            Box::new(PredefinedMenuItem::about(app, None, None)?),
            b.sep()?,
            b.item("settings")?,
            b.sep()?,
            Box::new(PredefinedMenuItem::hide(app, None)?),
            Box::new(PredefinedMenuItem::hide_others(app, None)?),
            Box::new(PredefinedMenuItem::show_all(app, None)?),
            b.sep()?,
            Box::new(PredefinedMenuItem::quit(app, None)?),
        ];
        let name = app.package_info().name.clone();
        let refs: Vec<&dyn IsMenuItem<Wry>> = app_items.iter().map(AsRef::as_ref).collect();
        top.push(Box::new(Submenu::with_items(app, name, true, &refs)?));
    }

    let mut file = b.items(&[
        "import",
        "import-folder-as-playlists",
        "sync-import",
        "sync-export",
    ])?;
    if !mac {
        file.push(b.sep()?);
        file.push(Box::new(PredefinedMenuItem::quit(app, None)?));
    }
    top.push(b.submenu("menu-file", &file)?);

    // The predefined clipboard items keep copy/paste working in the webview's text fields.
    let mut edit: Items = vec![
        Box::new(PredefinedMenuItem::undo(app, None)?),
        Box::new(PredefinedMenuItem::redo(app, None)?),
        b.sep()?,
        Box::new(PredefinedMenuItem::cut(app, None)?),
        Box::new(PredefinedMenuItem::copy(app, None)?),
        Box::new(PredefinedMenuItem::paste(app, None)?),
        Box::new(PredefinedMenuItem::select_all(app, None)?),
        b.sep()?,
    ];
    edit.extend(b.items(&["undo", "redo", "find-replace", "recipe"])?);
    top.push(b.submenu("menu-edit", &edit)?);

    let library = b.items(&[
        "check-missing",
        "relocate",
        "remap",
        "duplicates",
        "quick-fixes",
        "genres",
        "artists",
        "archive",
        "broken",
        "reload-tags",
        "lock-fields",
        "custom-tags",
    ])?;
    top.push(b.submenu("menu-library", &library)?);

    let view = b.items(&[
        "inspector",
        "theme-system",
        "theme-dark",
        "theme-light",
        "zoom-in",
        "zoom-out",
        "zoom-reset",
    ])?;
    top.push(b.submenu("menu-view", &view)?);

    let mut go = b.items(&["home", "library", "sync"])?;
    if !mac {
        go.push(b.item("settings")?);
    }
    top.push(b.submenu("menu-go", &go)?);

    let backup = b.items(&["backup-now", "backups", "diagnostics"])?;
    top.push(b.submenu("menu-backup", &backup)?);

    if mac {
        let window: Items = vec![
            Box::new(PredefinedMenuItem::minimize(app, None)?),
            Box::new(PredefinedMenuItem::maximize(app, None)?),
        ];
        top.push(b.submenu("menu-window", &window)?);
    }

    let help = b.items(&["shortcuts-help", "diagnostics"])?;
    top.push(b.submenu("menu-help", &help)?);

    let refs: Vec<&dyn IsMenuItem<Wry>> = top.iter().map(AsRef::as_ref).collect();
    Menu::with_items(app, &refs)
}

/// Installs the menu with the saved labels; called once from `setup`.
pub(crate) fn install(app: &AppHandle) -> tauri::Result<()> {
    app.manage(MenuLabels::default());
    app.set_menu(build(app, &BTreeMap::new())?)?;
    Ok(())
}

/// Forwards a click on a custom item to the UI, which runs the palette action with that id.
pub(crate) fn on_event(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref();
    if !LABELS.iter().any(|(k, _)| *k == id) {
        // Predefined items (copy, quit…) are handled natively.
        return;
    }
    let action = MenuAction { id: id.to_owned() };
    if let Err(e) = action.emit_to(app, "main") {
        tracing::warn!(error = %e, "failed to emit menu action");
    }
}

fn valid_label(label: &str) -> bool {
    !label.trim().is_empty()
        && label.chars().count() <= MAX_LABEL
        && !label.chars().any(char::is_control)
}

/// Replaces menu texts (localization). Unknown ids, long or control-character texts are refused.
#[tauri::command]
#[specta::specta]
pub(crate) fn menu_set_labels(
    app: AppHandle,
    state: State<'_, MenuLabels>,
    labels: Vec<MenuLabel>,
) -> Result<(), ApiError> {
    let bad = |msg: &'static str| ApiError::new(ErrorCode::InvalidInput, msg);
    if labels.len() > LABELS.len() {
        return Err(bad("too many labels"));
    }
    let mut next = BTreeMap::new();
    for l in labels {
        if !LABELS.iter().any(|(k, _)| *k == l.id) {
            return Err(bad("unknown menu id"));
        }
        if !valid_label(&l.label) {
            return Err(bad("invalid menu label"));
        }
        next.insert(l.id, l.label);
    }
    let menu = build(&app, &next).map_err(|e| ApiError::internal(e.to_string()))?;
    app.set_menu(menu)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    *state.0.lock().unwrap_or_else(PoisonError::into_inner) = next;
    Ok(())
}
