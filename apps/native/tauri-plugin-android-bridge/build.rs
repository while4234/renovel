fn main() {
    tauri_plugin::Builder::new(&[
        "mobile_open_document",
        "mobile_read_document",
        "mobile_create_document",
        "mobile_write_document",
        "mobile_set_credential",
        "mobile_get_credential",
        "mobile_delete_credential",
        "mobile_sync_multicast_lock",
        "mobile_set_appearance",
        "mobile_bridge_available",
    ])
    .android_path("android")
    .build();
}
