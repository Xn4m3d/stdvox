fn main() {
    // The speech engine links vulkan-1.lib without saying where it is.
    println!("cargo:rerun-if-env-changed=VULKAN_SDK");
    if let Ok(sdk) = std::env::var("VULKAN_SDK") {
        println!("cargo:rustc-link-search=native={sdk}\\Lib");
    }
    // Loaded on first use, so that a PC without it works on its processor (see `engine`).
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:vulkan-1.dll");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    // Declared here, a command is refused to every window that its file in `capabilities` does not name it for.
    let commands = tauri_build::AppManifest::new().commands(&[
        "latest",
        "behind",
        "voice",
        "show_session",
        "copy_text",
        "texts_height",
        "options",
        "set_options",
        "reset_options",
        "pause_shortcuts",
        "set_startup",
        "download",
        "stop_download",
        "downloads",
        "remove_model",
        "try_microphone",
        "hosts",
        "open_folder",
        "open_licences",
        "wanted_page",
        "updates",
        "check_updates",
        "install_update",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands)).expect("failed to run tauri-build");
}
