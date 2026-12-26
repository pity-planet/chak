fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&["dispatch"]);
    if let Err(e) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)) {
        println!("cargo::error={e:#}");
    }
}
