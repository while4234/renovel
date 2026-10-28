fn main() {
    println!("cargo:rerun-if-env-changed=RENOVEL_UPDATE_TEST_BASE");
    println!("cargo:rerun-if-env-changed=RENOVEL_PACKAGE_FLAVOR");
    println!("cargo:rerun-if-env-changed=RENOVEL_BUNDLED_VOICE");
    let flavor = std::env::var("RENOVEL_PACKAGE_FLAVOR").unwrap_or_else(|_| "lite".into());
    assert!(
        flavor == "lite" || flavor == "full",
        "invalid package flavor"
    );
    let source = if flavor == "full" {
        let path = std::path::PathBuf::from(
            std::env::var("RENOVEL_BUNDLED_VOICE")
                .expect("full packages require an explicitly verified voice archive"),
        );
        assert!(
            path.is_absolute() && path.is_file(),
            "voice archive missing"
        );
        println!("cargo:rerun-if-changed={}", path.display());
        format!(
            "pub const BUNDLED_VOICE: &[u8] = include_bytes!({:?});",
            path.to_string_lossy()
        )
    } else {
        "pub const BUNDLED_VOICE: &[u8] = &[];".into()
    };
    let source = format!(
        "{source}\npub const PACKAGE_MARKER: &str = {:?};",
        format!("RENOVEL_LISTENING_PACKAGE_{}_V1", flavor.to_uppercase())
    );
    std::fs::write(
        std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("bundled_voice.rs"),
        source,
    )
    .unwrap();
    tauri_build::build()
}
