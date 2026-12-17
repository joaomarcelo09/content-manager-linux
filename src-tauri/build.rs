fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_status",
        "practice",
        "get_library",
        "update_setup",
        "get_index",
        "refresh_library",
        "cancel_scan",
        "get_preview",
        "preview_diagnostics",
        "export_diagnostics",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).unwrap();
}
