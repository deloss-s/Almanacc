fn main() {
    // Listing the commands makes Tauri check them against `capabilities/`.
    let commands = tauri_build::AppManifest::new().commands(&[
        "app_info",
        "set_demo_mode",
        "accounts",
        "messages",
        "search_messages",
        "message_frame",
        "sync_now",
        "sync_runs",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands))
        .expect("failed to run the Tauri build script");
}
