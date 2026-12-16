use std::path::{Path, PathBuf};

fn main() {
    // The app binary's link settings (Apple: Swift's rpath, deployment target;
    // Windows: the WinUI runtime next to it, its manifest, icon and version, no console).
    prism_build::link_app();
    windows_runtime_next_to_exe();
    // The translations are compiled in by `rust_i18n::i18n!`: rebuild when they change.
    println!("cargo:rerun-if-changed=locales");
}

/// Windows: recent Cargo nests a build script's output one level deeper
/// (`<profile>/build/<pkg>/<hash>/out`), so prismsdk-build 0.7.4 copies the
/// WinUI runtime into `<profile>/build` instead of next to the executable,
/// and the app cannot start. Copy it to the profile directory as well.
fn windows_runtime_next_to_exe() {
    use prism_build::winappsdk;
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let native = std::env::var_os("CARGO_FEATURE_NATIVE").is_some();
    if !windows
        || !native
        || std::env::var_os("PRISM_WINAPPSDK_NO_COPY").is_some()
        || winappsdk::packaged()
    {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let Some(profile) = profile_of(&out) else {
        return;
    };
    if profile != winappsdk::profile_dir() {
        winappsdk::deploy(&winappsdk::sdk_dir(), profile);
    }
}

/// The profile directory (`target/debug`) above a build script's `OUT_DIR`:
/// the parent of its `build` directory.
fn profile_of(out: &Path) -> Option<&Path> {
    out.ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(Path::parent)
}
