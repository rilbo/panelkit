fn main() {
    // The app binary's link settings (Apple: Swift's rpath, deployment target;
    // Windows: the WinUI runtime next to it, its manifest, icon and version, no console).
    prism_build::link_app();
}
