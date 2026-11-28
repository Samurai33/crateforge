//! T000 spike shell: loads the benchmark page and prints its JSON report.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Receives the benchmark report from the webview, prints it and quits.
#[tauri::command]
fn bench_report(app: tauri::AppHandle, json: &str) {
    println!("BENCH_REPORT {json}");
    if std::env::var_os("CF_BENCH_EXIT").is_some() {
        app.exit(0);
    }
}

fn main() {
    if let Err(e) = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![bench_report])
        .run(tauri::generate_context!())
    {
        eprintln!("tauri error: {e}");
        std::process::exit(1);
    }
}
