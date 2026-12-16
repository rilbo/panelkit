//! PanelKit: a friendly desktop app for the Hostinger VPS Game Panel
//! (CubeCoders AMP). The panel's API lives in `amp-client`; this crate is
//! only the interface.
//!
//! Screens:
//! - `/`               sign-in (resumes a remembered session on its own)
//! - `/servers`        the instances, with start / stop / restart
//! - `/servers/new`    create an instance (a sheet)
//! - `/servers/:id`    one instance: console, files, settings, backups
//!
//! Every string people see comes from `locales/<lang>.yml` through `t!`.

mod backups;
mod console;
mod create;
mod files;
mod instance;
mod instances;
mod login;
mod preferences;
mod settings;
mod state;
mod theme;

use prism::prelude::*;
use prism::ui;

// The translations, built into the binary. A missing key falls back to English.
rust_i18n::i18n!("locales", fallback = "en");

/// The app (`main.rs` calls it).
pub fn run() {
    let lang = pick_locale();
    rust_i18n::set_locale(&lang);
    let (w, h) = dev_size().unwrap_or((1120., 760.));
    Application::new()
        .title("PanelKit")
        // Prism's own texts (the "‹ Back" button, dialogs) follow the same language.
        .locale(&lang)
        .size(w, h)
        .min_size(760., 560.)
        .assets(concat!(env!("CARGO_MANIFEST_DIR"), "/assets"))
        .run(|cx| {
            ui::set_theme(cx, theme::theme());
            cx.set_global(state::Conn::default());
            preferences::apply_saved(cx);
            Router::new()
                .tint(theme::accent())
                .route("/", |cx, _| cx.new_entity(login::Login::new))
                .route("/servers", |cx, _| cx.new_entity(instances::Instances::new))
                .route("/servers/new", |cx, _| cx.new_entity(create::Create::new))
                .route("/preferences", |cx, _| {
                    cx.new_entity(preferences::Preferences::new)
                })
                .route("/servers/:id", |cx, p| {
                    let id = p.get("id").unwrap_or_default().to_string();
                    cx.new_entity(move |cx| instance::InstanceScreen::new(id, cx))
                })
                .build(cx)
        });
}

/// The UI language: PANELKIT_LANG (e.g. `fr`, `en`) or else the system's, when a
/// `locales/<lang>.yml` exists for it (`fr-FR` → `fr`); English otherwise.
fn pick_locale() -> String {
    resolve_locale("system")
}

/// The language to use for a saved choice (`system`, `en`, `fr`…).
/// PANELKIT_LANG wins; `system` (or an unknown choice) follows the system.
pub(crate) fn resolve_locale(choice: &str) -> String {
    let wanted = std::env::var("PANELKIT_LANG")
        .ok()
        .or_else(|| (choice != "system" && !choice.is_empty()).then(|| choice.to_string()))
        .or_else(sys_locale::get_locale)
        .unwrap_or_default();
    let lang = wanted
        .split(['-', '_', '.'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    if rust_i18n::available_locales!().contains(&lang.as_str()) {
        lang
    } else {
        "en".into()
    }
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    /// Every key of a locale file, nested maps flattened to `a.b.c`.
    fn keys(file: &str) -> BTreeSet<String> {
        fn walk(prefix: &str, v: &serde_yaml::Value, out: &mut BTreeSet<String>) {
            match v {
                serde_yaml::Value::Mapping(m) => {
                    for (k, v) in m {
                        let k = k.as_str().expect("locale keys are strings");
                        let path = if prefix.is_empty() {
                            k.to_string()
                        } else {
                            format!("{prefix}.{k}")
                        };
                        walk(&path, v, out);
                    }
                }
                _ => {
                    out.insert(prefix.to_string());
                }
            }
        }
        let path = format!("{}/locales/{file}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).expect("locale file");
        let root: serde_yaml::Value = serde_yaml::from_str(&text).expect("valid YAML");
        let mut out = BTreeSet::new();
        walk("", &root, &mut out);
        out
    }

    #[test]
    fn locales_have_the_same_keys() {
        let (en, fr) = (keys("en.yml"), keys("fr.yml"));
        assert!(!en.is_empty());
        let only_en: Vec<_> = en.difference(&fr).collect();
        let only_fr: Vec<_> = fr.difference(&en).collect();
        assert!(
            only_en.is_empty() && only_fr.is_empty(),
            "missing in fr.yml: {only_en:?}; missing in en.yml: {only_fr:?}"
        );
    }
}
