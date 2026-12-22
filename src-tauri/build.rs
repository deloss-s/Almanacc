fn main() {
    // Listing the commands makes Tauri check them against `capabilities/`.
    let commands = tauri_build::AppManifest::new().commands(&[
        "app_info",
        "set_demo_mode",
        "accounts",
        "folders",
        "unread_counts",
        "conversations",
        "search_messages",
        "thread",
        "change_threads",
        "restore_messages",
        "draft",
        "save_draft",
        "delete_draft",
        "send_draft",
        "contacts",
        "calendars",
        "set_calendar_visible",
        "events",
        "save_event",
        "delete_event",
        "task_lists",
        "tasks",
        "save_task",
        "delete_task",
        "ui_state",
        "set_ui_state",
        "message_frame",
        "sync_now",
        "sync_runs",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands))
        .expect("failed to run the Tauri build script");
}
