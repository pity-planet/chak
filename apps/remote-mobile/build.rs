fn main() {
    let commands =
        &["phone_visible", "phone_state", "phone_pair", "phone_use", "phone_leave", "phone_forget", "phone_call"];
    let manifest = tauri_build::AppManifest::new().commands(commands);
    if let Err(e) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)) {
        println!("cargo::error={e:#}");
    }
}
