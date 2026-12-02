//! Grid benchmark shell: loads the built bench page in the platform webview, prints its JSON
//! report as `BENCH_REPORT {json}` on stdout and exits. A watchdog ends a hung run.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::time::Duration;

/// Default wall-clock budget for a whole run (page load + all scenarios).
const DEFAULT_TIMEOUT_SECS: u64 = 180;

/// Receives the report (or `{"error": ...}`) from the webview, prints it and quits.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri injects AppHandle by value
fn bench_report(app: tauri::AppHandle, json: &str) {
    println!("BENCH_REPORT {json}");
    app.exit(0);
}

fn main() {
    let secs = std::env::var("CF_BENCH_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_TIMEOUT_SECS);
    // No `timeout(1)` on macOS runners, so the shell enforces its own budget.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        println!("BENCH_REPORT {{\"error\":\"timeout after {secs}s\"}}");
        std::process::exit(2);
    });
    if let Err(e) = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![bench_report])
        .run(tauri::generate_context!())
    {
        eprintln!("tauri error: {e}");
        std::process::exit(1);
    }
}
