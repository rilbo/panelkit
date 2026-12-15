//! Shared state (the signed-in panel, the last instance list) and small
//! formatting helpers.

use amp_client::{AppState, Error, Instance, Panel};
use prism::Div;
use prism::prelude::*;
use prism::ui::{self, Theme};

/// The signed-in panel, set by the sign-in screen.
#[derive(Default)]
pub struct Conn {
    pub panel: Option<Panel>,
    /// The last instance list, so a detail screen can open at once.
    pub instances: Vec<Instance>,
}

pub fn panel(cx: &App) -> Option<Panel> {
    cx.try_global::<Conn>().and_then(|c| c.panel.clone())
}

pub fn cached_instance(cx: &App, id: &str) -> Option<Instance> {
    cx.try_global::<Conn>()
        .and_then(|c| c.instances.iter().find(|i| i.id == id).cloned())
}

/// Storage keys (plain storage: not secrets).
pub const KEY_URL: &str = "account.url";
pub const KEY_USER: &str = "account.user";
/// Secure storage key of the remember token.
pub const KEY_TOKEN: &str = "account.token";

/// An error in French, for people.
pub fn describe(e: &Error) -> String {
    match e {
        Error::InvalidUrl(_) => "Adresse du panel invalide. Exemple : srv123456.hstgr.cloud".into(),
        Error::Network(d) => {
            format!("Impossible de joindre le panel. Vérifie l'adresse et ta connexion. ({d})")
        }
        Error::Http { status, .. } => format!("Le panel a répondu une erreur HTTP {status}."),
        Error::Unauthorized => "Session expirée ou droits insuffisants. Reconnecte-toi.".into(),
        Error::Api(r) => format!("Le panel a refusé : {r}"),
        Error::Decode(d) => format!("Réponse inattendue du panel ({d})."),
        Error::Io(d) => format!("Erreur de fichier : {d}"),
        Error::Cancelled => "Annulé.".into(),
    }
}

pub fn toast_error(cx: &mut App, msg: impl Into<String>) {
    ui::show_toast(cx, ui::toast(msg.into()).tone(ui::Variant::Danger));
}

pub fn toast_ok(cx: &mut App, msg: impl Into<String>) {
    ui::show_toast(cx, ui::toast(msg.into()));
}

/// How a state looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Busy,
    Bad,
    Off,
}

/// The state in words and its tone.
pub fn state_label(state: AppState, instance_running: bool) -> (&'static str, Tone) {
    if !instance_running {
        return ("Instance éteinte", Tone::Off);
    }
    match state {
        AppState::Ready => ("En ligne", Tone::Ok),
        AppState::Starting | AppState::PreStart | AppState::Configuring => {
            ("Démarrage…", Tone::Busy)
        }
        AppState::Restarting => ("Redémarrage…", Tone::Busy),
        AppState::Stopping | AppState::PreparingForSleep => ("Arrêt…", Tone::Busy),
        AppState::Installing => ("Installation…", Tone::Busy),
        AppState::Updating => ("Mise à jour…", Tone::Busy),
        AppState::Sleeping => ("En veille", Tone::Off),
        AppState::Failed => ("En échec", Tone::Bad),
        AppState::Suspended => ("Suspendu", Tone::Bad),
        AppState::AwaitingUserInput => ("Action requise", Tone::Busy),
        AppState::Stopped | AppState::Undefined => ("Arrêté", Tone::Off),
        _ => ("Inconnu", Tone::Off),
    }
}

/// A status pill: a colored dot and the state.
pub fn pill(cx: &App, label: &str, tone: Tone) -> Div {
    let t = Theme::of(cx);
    let color = match tone {
        Tone::Ok => rgb(0x22C55E),
        Tone::Busy => rgb(0xF59E0B),
        Tone::Bad => t.danger,
        Tone::Off => t.muted,
    };
    div()
        .flex_row()
        .items_center()
        .gap(6.)
        .px(10.)
        .py(4.)
        .rounded(999.)
        .bg(t.surface_alt)
        .child(div().w(px(8.)).h(px(8.)).rounded(4.).bg(color))
        .child(text(label.to_string()).text_size(12.).medium())
}

/// `12042 MB` → `11,8 Go`.
pub fn mb(v: f64) -> String {
    if v >= 1024. {
        format!("{:.1} Go", v / 1024.).replace('.', ",")
    } else {
        format!("{v:.0} Mo")
    }
}

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["o", "Ko", "Mo", "Go", "To"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024. && u < UNITS.len() - 1 {
        v /= 1024.;
        u += 1;
    }
    if u == 0 {
        format!("{n} o")
    } else {
        format!("{v:.1} {}", UNITS[u]).replace('.', ",")
    }
}

/// `0:11:15:31` (d:h:m:s) → `11 h 15 min`.
pub fn uptime(s: &str) -> String {
    let parts: Vec<u64> = s.split([':', '.']).filter_map(|p| p.parse().ok()).collect();
    let (d, h, m) = match parts.as_slice() {
        [d, h, m, _s, ..] => (*d, *h, *m),
        [h, m, _s] => (0, *h, *m),
        _ => return s.to_string(),
    };
    match (d, h) {
        (0, 0) => format!("{m} min"),
        (0, h) => format!("{h} h {m:02} min"),
        (d, h) => format!("{d} j {h} h"),
    }
}

/// Milliseconds since 1970 → the date and time in the user's locale and time zone.
pub fn when(cx: &App, ms: Option<i64>) -> String {
    let Some(ms) = ms else { return String::new() };
    let unix = ms as f64 / 1000.;
    format!(
        "{} {}",
        cx.format_date(unix, DateStyle::Short),
        cx.format_time(unix)
    )
}

/// Starts the game: the instance first if it is off, else the game inside it.
pub fn start_game(panel: &Panel, inst: &Instance) -> Result<(), Error> {
    if !inst.running {
        panel.start_instance(&inst.instance_name)
    } else {
        panel.open_instance(inst)?.start()
    }
}

pub fn stop_game(panel: &Panel, inst: &Instance) -> Result<(), Error> {
    panel.open_instance(inst)?.stop()
}

pub fn restart_game(panel: &Panel, inst: &Instance) -> Result<(), Error> {
    if !inst.running {
        panel.start_instance(&inst.instance_name)
    } else {
        panel.open_instance(inst)?.restart()
    }
}

/// Pill-shaped tabs: the selected one filled with the accent.
pub fn segmented<T: 'static>(
    cx: &Context<T>,
    labels: &[&str],
    selected: usize,
    on_pick: impl Fn(&mut T, usize) + Clone + 'static,
) -> Div {
    let t = Theme::of(cx);
    let mut row = div()
        .flex_row()
        .gap(4.)
        .p(4.)
        .rounded(12.)
        .bg(t.surface_alt)
        .self_start();
    for (i, label) in labels.iter().enumerate() {
        let on = i == selected;
        let pick = on_pick.clone();
        row = row.child(
            div()
                .px(14.)
                .py(7.)
                .rounded(9.)
                .cursor(Cursor::Pointer)
                .when(on, |d| {
                    d.bg(t.surface).shadow(prism::decoration::Shadow::new(
                        0.,
                        1.,
                        3.,
                        rgba(0x000000, 0.12),
                    ))
                })
                .on_click(cx.listener(move |this, _, _| pick(this, i)))
                .accessibility_label(label.to_string())
                .child(
                    text(label.to_string())
                        .text_size(14.)
                        .medium()
                        .text_color(if on { t.text } else { t.muted }),
                ),
        );
    }
    row
}

/// A raised panel (prism-ui's card takes no layout styles).
pub fn card(t: &Theme) -> Div {
    div()
        .p(16.)
        .gap(12.)
        .rounded(14.)
        .bg(t.surface)
        .border(1.)
        .border_color(t.border)
}

/// A gauge row: label, value and a thin bar.
pub fn gauge(cx: &App, label: &str, value: String, fraction: f32) -> Div {
    gauge_with(cx, label, value, fraction, false)
}

/// A gauge where full is good (TPS).
pub fn gauge_good(cx: &App, label: &str, value: String, fraction: f32) -> Div {
    gauge_with(cx, label, value, fraction, true)
}

fn gauge_with(cx: &App, label: &str, value: String, fraction: f32, full_is_good: bool) -> Div {
    let t = Theme::of(cx);
    let load = if full_is_good {
        1. - fraction
    } else {
        fraction
    };
    let color = if full_is_good && load < 0.25 {
        rgb(0x22C55E)
    } else if load > 0.9 {
        t.danger
    } else if load > 0.75 {
        rgb(0xF59E0B)
    } else {
        t.accent
    };
    div()
        .flex_1()
        .gap(4.)
        .min_w(px(90.))
        .child(
            div()
                .flex_row()
                .justify_between()
                .child(text(label.to_string()).text_size(12.).text_color(t.muted))
                .child(text(value).text_size(12.).semibold().tabular_nums()),
        )
        .child(
            div().h(px(4.)).rounded(2.).bg(t.border).flex_row().child(
                div()
                    .h(px(4.))
                    .w(relative(fraction.clamp(0., 1.)))
                    .rounded(2.)
                    .bg(color),
            ),
        )
}

/// Runs blocking `work` on the pool and hands the result to `done` on the UI thread.
pub fn run_bg<T: 'static, R: Send + 'static>(
    cx: &mut Context<T>,
    work: impl FnOnce() -> R + Send + 'static,
    done: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        let r = cx.background(work).await;
        cx.update_entity(&this, |t, cx| done(t, r, cx));
    })
    .cancel_on_release();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(mb(512.), "512 Mo");
        assert_eq!(mb(12042.), "11,8 Go");
        assert_eq!(bytes(10), "10 o");
        assert_eq!(bytes(1536), "1,5 Ko");
        assert_eq!(uptime("0:11:15:31"), "11 h 15 min");
        assert_eq!(uptime("0:00:05:00"), "5 min");
        assert_eq!(uptime("2:03:00:00"), "2 j 3 h");
    }
}
