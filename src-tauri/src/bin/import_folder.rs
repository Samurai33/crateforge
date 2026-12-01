//! Imports a music folder into the local library without the UI (dev tool, feature `dev-tools`).
//! Usage: `pnpm import:dev <folder>`. Same pipeline as the app's import job.
#![forbid(unsafe_code)]

use anyhow::{Context as _, bail};
use cf_db::Db;
use cf_scan::{PathPolicy, import::import_folder};

fn main() -> anyhow::Result<()> {
    let Some(folder) = std::env::args().nth(1) else {
        bail!("usage: import-folder <folder>")
    };
    cf_tags::init_limits();
    let dir = crateforge_lib::dev_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let db = Db::open(&dir.join("library.db"))?;
    let backup = dir.join("library.db.pre-import.bak");
    let _ = std::fs::remove_file(&backup);
    db.backup_to(&backup).context("backing up before import")?;
    let mut policy = PathPolicy::new();
    policy.add_root(&folder).context("approving folder")?;
    let root = policy.check(&folder).context("checking folder")?;
    let art = crateforge_lib::dev_art_store()?;
    let started = std::time::Instant::now();
    let report = import_folder(
        &db,
        &root,
        cf_core::time::now_ms(),
        &art,
        &|_, _, _| {},
        &|| false,
    )?;
    eprintln!("{report:?} in {:.2?}", started.elapsed());
    Ok(())
}
