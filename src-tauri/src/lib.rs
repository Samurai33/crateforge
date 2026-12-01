//! CrateForge desktop shell. The only crate that knows about Tauri/IPC (ARCHITECTURE.md §1).
#![forbid(unsafe_code)]

mod art_protocol;
mod commands;

use tauri_specta::{Builder, collect_commands};

/// Path of the generated TypeScript bindings, relative to `src-tauri/`.
pub const BINDINGS_PATH: &str = "../src/bindings.ts";

/// Single source of truth for every command/event exposed to the UI.
pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![commands::app_info])
        // The error contract every fallible command uses (ARCHITECTURE.md §3).
        .typ::<cf_core::ApiError>()
}

/// Starts the application.
pub fn run() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let builder = specta_builder();
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol(
            art_protocol::SCHEME,
            |ctx, request, responder| {
                art_protocol::handle(&ctx, &request, responder);
            },
        )
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
