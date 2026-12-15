//! PanelKit: a friendly desktop app for the Hostinger VPS Game Panel
//! (CubeCoders AMP). The panel's API lives in `amp-client`; this crate is
//! only the interface.
//!
//! Screens:
//! - `/`               sign-in (resumes a remembered session on its own)
//! - `/servers`        the instances, with start / stop / restart
//! - `/servers/new`    create an instance (a sheet)
//! - `/servers/:id`    one instance: console, files, settings, backups

mod backups;
mod console;
mod create;
mod files;
mod instance;
mod instances;
mod login;
mod settings;
mod state;

use prism::prelude::*;
use prism::ui::{self, Theme};

/// The app (`main.rs` calls it).
pub fn run() {
    let (w, h) = dev_size().unwrap_or((1120., 760.));
    Application::new()
        .title("PanelKit")
        .size(w, h)
        .min_size(760., 560.)
        .assets(concat!(env!("CARGO_MANIFEST_DIR"), "/assets"))
        .run(|cx| {
            ui::set_theme(cx, theme());
            cx.set_global(state::Conn::default());
            Router::new()
                .tint(rgb(0x7C5CFF))
                .route("/", |cx, _| cx.new_entity(login::Login::new))
                .route("/servers", |cx, _| cx.new_entity(instances::Instances::new))
                .route("/servers/new", |cx, _| cx.new_entity(create::Create::new))
                .route("/servers/:id", |cx, p| {
                    let id = p.get("id").unwrap_or_default().to_string();
                    cx.new_entity(move |cx| instance::InstanceScreen::new(id, cx))
                })
                .build(cx)
        });
}

/// The app's theme: the system's light or dark, with PanelKit's accent.
fn theme() -> Theme {
    // Development only: PANELKIT_DEV_THEME=light|dark forces one (screenshots).
    #[cfg(debug_assertions)]
    match std::env::var("PANELKIT_DEV_THEME").as_deref() {
        Ok("light") => return Theme::light().accent(rgb(0x7C5CFF)).radius(10.),
        Ok("dark") => return Theme::dark().accent(rgb(0x7C5CFF)).radius(10.),
        _ => {}
    }
    Theme::system().accent(rgb(0x7C5CFF)).radius(10.)
}

/// Development only: PANELKIT_DEV_SIZE=1440x900 sets the window size (screenshots).
fn dev_size() -> Option<(f32, f32)> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let v = std::env::var("PANELKIT_DEV_SIZE").ok()?;
    let (w, h) = v.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

prism::android_main!(run);
