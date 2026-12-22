fn main() {
    // No commands: only Rust calls this plugin, never the WebView.
    tauri_plugin::Builder::new(&[])
        .android_path("android")
        .build();
}
