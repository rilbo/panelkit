fn main() {
    // The app binary's link settings (Apple: Swift's rpath, deployment target;
    // Windows: the WinUI runtime next to it, its manifest, icon and version, no console).
    prism_build::link_app();
    // The translations are compiled in by `rust_i18n::i18n!`: rebuild when they change.
    println!("cargo:rerun-if-changed=locales");
}
