//! T000 spike shell: loads the benchmark page and prints its JSON report.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Receives a (partial or final) benchmark report from the webview, prints it, quits when done.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri injects AppHandle by value
fn bench_report(app: tauri::AppHandle, json: &str, done: bool) {
    println!("{} {json}", if done { "BENCH_REPORT" } else { "BENCH_PARTIAL" });
    if done && std::env::var_os("CF_BENCH_EXIT").is_some() {
        app.exit(0);
    }
}

fn main() {
    if let Err(e) = tauri::Builder::default()
        .setup(|app| {
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
                .title("CrateForge spike")
                .inner_size(1280.0, 800.0)
                // Diagnostics channel independent of IPC/ACL: the page navigates to
                // https://cf-diag.invalid/<msg>; we print it and cancel the navigation.
                .on_navigation(|url| {
                    if url.host_str() == Some("cf-diag.invalid") {
                        println!("BENCH_DIAG {}", url.path());
                        return false;
                    }
                    true
                })
                .on_page_load(|_, payload| {
                    println!("BENCH_DIAG page-load {:?} {}", payload.event(), payload.url());
                })
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![bench_report])
        .run(tauri::generate_context!())
    {
        eprintln!("tauri error: {e}");
        std::process::exit(1);
    }
}
