//! Saved views (LIB-03): a named search + sort + column layout, kept in `setting`.
//! Everything comes from the UI, so every part is validated and bounded before it's stored.

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Db, DbError, Result, library::SortSpec};

const KEY: &str = "saved_views";
const MAX_VIEWS: usize = 50;
const MAX_NAME: usize = 64;
const MAX_SEARCH: usize = 500;
const MAX_COLUMNS: usize = 64;
const MAX_COLUMN_ID: usize = 32;

/// Grid columns: order, hidden ids and widths (px). Ids are the grid's own column ids.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ColumnLayout {
    pub order: Vec<String>,
    pub hidden: Vec<String>,
    pub widths: Vec<(String, u32)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SavedView {
    pub name: String,
    pub search: String,
    pub sort: Vec<SortSpec>,
    pub columns: ColumnLayout,
}

fn column_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_COLUMN_ID
        && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// Trims the name and checks every part; widths are clamped to 40–1000 px.
fn validate(mut view: SavedView) -> Result<SavedView> {
    let name: String = view.name.chars().filter(|c| !c.is_control()).collect();
    name.trim().clone_into(&mut view.name);
    if view.name.is_empty() || view.name.chars().count() > MAX_NAME {
        return Err(DbError::Invalid("name must be 1–64 characters"));
    }
    if view.search.len() > MAX_SEARCH {
        return Err(DbError::Invalid("search text too long"));
    }
    view.sort.truncate(crate::library::MAX_SORTS);
    let cols = &mut view.columns;
    if cols.order.len() > MAX_COLUMNS
        || cols.hidden.len() > MAX_COLUMNS
        || cols.widths.len() > MAX_COLUMNS
    {
        return Err(DbError::Invalid("too many columns"));
    }
    let ids_ok = cols
        .order
        .iter()
        .chain(&cols.hidden)
        .chain(cols.widths.iter().map(|(id, _)| id))
        .all(|id| column_id_ok(id));
    if !ids_ok {
        return Err(DbError::Invalid("invalid column id"));
    }
    for (_, w) in &mut cols.widths {
        *w = (*w).clamp(40, 1000);
    }
    Ok(view)
}

impl Db {
    pub fn views(&self) -> Result<Vec<SavedView>> {
        self.read(|conn| {
            let raw: Option<String> = conn
                .query_row("SELECT value FROM setting WHERE key = ?1", [KEY], |r| {
                    r.get(0)
                })
                .optional()?;
            Ok(raw
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default())
        })
    }

    /// Saves (or replaces, by name ignoring case) a view. Returns the updated list.
    pub fn save_view(&self, view: SavedView) -> Result<Vec<SavedView>> {
        let view = validate(view)?;
        let mut list = self.views()?;
        list.retain(|v| !v.name.eq_ignore_ascii_case(&view.name));
        if list.len() >= MAX_VIEWS {
            return Err(DbError::Invalid("too many views"));
        }
        list.push(view);
        self.store_views(&list)?;
        Ok(list)
    }

    pub fn delete_view(&self, name: &str) -> Result<Vec<SavedView>> {
        let mut list = self.views()?;
        list.retain(|v| v.name != name);
        self.store_views(&list)?;
        Ok(list)
    }

    fn store_views(&self, list: &[SavedView]) -> Result<()> {
        let json = serde_json::to_string(list)?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [KEY, json.as_str()],
            )?;
            Ok(())
        })
    }
}
