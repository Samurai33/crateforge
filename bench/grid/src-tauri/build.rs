//! One command, one permission: `bench_report` (same ACL scheme as the app, SECURITY.md §2).
fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(&["bench_report"])),
    )
    .expect("failed to run tauri-build");
}
