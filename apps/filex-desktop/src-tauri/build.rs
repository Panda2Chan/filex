fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        stage_windows_service_binary();
    }
    tauri_build::build();
}

fn stage_windows_service_binary() {
    use std::path::PathBuf;

    let manifest_dir = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"),
    );
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "debug".to_string());
    let target_dir = std::env::var("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| manifest_dir.join("../../..").join("target"));

    let release_bin = target_dir.join("release").join("filex-service.exe");
    let debug_bin = target_dir.join("debug").join("filex-service.exe");

    println!("cargo:rerun-if-changed={}", release_bin.display());
    println!("cargo:rerun-if-changed={}", debug_bin.display());

    let stage_dir = manifest_dir.join("bundled-win");
    std::fs::create_dir_all(&stage_dir).expect("failed to create bundled-win directory");
    let dst = stage_dir.join("filex-service.exe");

    if release_bin.is_file() {
        std::fs::copy(&release_bin, &dst).expect("failed to copy release filex-service.exe");
    } else if profile == "release" {
        panic!(
            "Release build requires {} to exist. Run `cargo build --release -p filex-service` first.",
            release_bin.display()
        );
    } else if debug_bin.is_file() {
        std::fs::copy(&debug_bin, &dst).expect("failed to copy debug filex-service.exe");
    } else if !dst.exists() {
        // Dev placeholder so `cargo check` / `tauri dev` can pass before filex-service is built.
        // Runtime `find_bundled_service_exe` checks file len > 0 and ignores empty placeholders.
        std::fs::write(&dst, []).expect("failed to create dev placeholder filex-service.exe");
    }
}
