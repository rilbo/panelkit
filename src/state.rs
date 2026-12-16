//! Shared state (the signed-in panel, the last instance list) and small
//! formatting helpers.

use crate::instances::Action;
use amp_client::{AppState, Error, Instance, Panel};
use prism::Div;
use prism::prelude::*;
use prism::ui::{self, Theme};
use rust_i18n::t;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The signed-in panel, set by the sign-in screen.
#[derive(Default)]
pub struct Conn {
    pub panel: Option<Panel>,
    /// The last instance list, so a detail screen can open at once.
    pub instances: Vec<Instance>,
    /// What an instance said itself, and when (its screen asks every 1.5 s).
    /// The panel's list can lag several seconds behind it.
    live: HashMap<String, (AppState, Instant)>,
    /// Start / stop / restart asked for, until the state moves.
    pending: HashMap<String, Pending>,
}

struct Pending {
    action: Action,
    /// The state when it was asked for: once it changes, the action shows.
    from: (AppState, bool),
    at: Instant,
}

/// How long an instance's own word beats the panel's list.
const LIVE_FOR: Duration = Duration::from_secs(10);
/// How long an action shows before we trust the list again.
const PENDING_FOR: Duration = Duration::from_secs(60);

/// The freshest known state and whether the instance itself is on.
fn observed(
    live: &HashMap<String, (AppState, Instant)>,
    inst: &Instance,
    now: Instant,
) -> (AppState, bool) {
    match live.get(&inst.id) {
        Some((s, at)) if now.duration_since(*at) < LIVE_FOR => (*s, true),
        _ => (inst.app_state, inst.running),
    }
}

/// The state to show and whether the instance is on: an action just asked
/// for, else what the instance said in the last seconds, else the list.
pub fn shown(cx: &App, inst: &Instance) -> (AppState, bool) {
    match cx.try_global::<Conn>() {
        Some(c) => shown_in(c, inst, Instant::now()),
        None => (inst.app_state, inst.running),
    }
}

fn shown_in(c: &Conn, inst: &Instance, now: Instant) -> (AppState, bool) {
    match c.pending.get(&inst.id) {
        Some(p) if now.duration_since(p.at) < PENDING_FOR => (p.action.leads_to(), true),
        _ => observed(&c.live, inst, now),
    }
}

/// Shows an action at once on every screen, before the panel reports it.
pub fn begin(cx: &mut App, inst: &Instance, action: Action) {
    cx.update_global(|c: &mut Conn| {
        let from = observed(&c.live, inst, Instant::now());
        c.pending.insert(
            inst.id.clone(),
            Pending {
                action,
                from,
                at: Instant::now(),
            },
        );
    });
}

/// The action failed: show the real state again.
pub fn cancel(cx: &mut App, id: &str) {
    cx.update_global(|c: &mut Conn| c.pending.remove(id));
}

/// A fresh instance list from the panel.
pub fn saw_list(cx: &mut App, list: Vec<Instance>) {
    cx.update_global(|c: &mut Conn| {
        c.instances = list;
        settle(c);
    });
}

/// What the instance itself just said. Re-renders only when it changes.
pub fn saw_live(cx: &mut App, id: &str, state: AppState) {
    let changed = cx
        .try_global::<Conn>()
        .and_then(|c| c.live.get(id))
        .is_none_or(|(s, _)| *s != state);
    let write = |c: &mut Conn| {
        c.live.insert(id.to_string(), (state, Instant::now()));
        settle(c);
    };
    if changed {
        cx.update_global(write);
    } else {
        cx.update_global_quiet(write);
    }
}

/// Drops the actions whose state has moved on (or that waited too long).
fn settle(c: &mut Conn) {
    let now = Instant::now();
    let Conn {
        instances,
        pending,
        live,
        ..
    } = c;
    pending.retain(|id, p| {
        let Some(inst) = instances.iter().find(|i| &i.id == id) else {
            return false;
        };
        observed(live, inst, now) == p.from && now.duration_since(p.at) < PENDING_FOR
    });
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

/// An error in the UI language, for people.
pub fn describe(e: &Error) -> String {
    match e {
        Error::InvalidUrl(_) => t!("common.error.invalid_url"),
        Error::Network(d) => t!("common.error.network", detail = d),
        Error::Http { status, .. } => t!("common.error.http", status = status),
        Error::Unauthorized => t!("common.error.unauthorized"),
        Error::Api(r) => t!("common.error.api", reason = r),
        Error::Decode(d) => t!("common.error.decode", detail = d),
        Error::Io(d) => t!("common.error.io", detail = d),
        Error::Cancelled => t!("common.error.cancelled"),
    }
    .into_owned()
}

pub fn toast_error(cx: &mut App, msg: impl Into<String>) {
    ui::show_toast(cx, ui::toast(msg.into()).tone(ui::Variant::Danger));
}

pub fn toast_ok(cx: &mut App, msg: impl Into<String>) {
    ui::show_toast(cx, ui::toast(msg.into()));
}

/// The text copied last: its button says « Copied ✓ » for a moment.
#[derive(Default)]
struct Copied {
    text: Option<String>,
    /// Counts copies, so an older timer does not clear a newer one.
    n: u64,
}

const COPIED_FOR: Duration = Duration::from_millis(1600);

/// A small ghost « Copy » button that turns into « Copied ✓ » once the text
/// is on the clipboard (a toast says so if the copy failed).
pub fn copy_button(cx: &App, value: &str) -> ui::Button {
    let done = cx
        .try_global::<Copied>()
        .and_then(|c| c.text.as_deref())
        .is_some_and(|t| t == value);
    let label = if done {
        t!("common.copied")
    } else {
        t!("common.copy")
    };
    let copied = value.to_string();
    ui::button(label)
        .small()
        .ghost()
        .copy_on_click(value.to_string())
        .on_copied(Rc::new(move |e: &CopiedEvent, app: &mut App| {
            if e.result.is_err() {
                toast_error(app, t!("common.copy_failed"));
                return;
            }
            let text = copied.clone();
            let n = app.update_global(|c: &mut Copied| {
                c.n += 1;
                c.text = Some(text);
                c.n
            });
            app.spawn(async move |cx| {
                cx.sleep(COPIED_FOR).await;
                cx.update(|app| {
                    if app.try_global::<Copied>().is_some_and(|c| c.n == n) {
                        app.update_global(|c: &mut Copied| c.text = None);
                    }
                });
            });
        }))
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
pub fn state_label(state: AppState, instance_running: bool) -> (String, Tone) {
    let (key, tone) = if !instance_running {
        ("common.status.instance_off", Tone::Off)
    } else {
        match state {
            AppState::Ready => ("common.status.online", Tone::Ok),
            AppState::Starting | AppState::PreStart | AppState::Configuring => {
                ("common.status.starting", Tone::Busy)
            }
            AppState::Restarting => ("common.status.restarting", Tone::Busy),
            AppState::Stopping | AppState::PreparingForSleep => {
                ("common.status.stopping", Tone::Busy)
            }
            AppState::Installing => ("common.status.installing", Tone::Busy),
            AppState::Updating => ("common.status.updating", Tone::Busy),
            AppState::Sleeping => ("common.status.sleeping", Tone::Off),
            AppState::Failed => ("common.status.failed", Tone::Bad),
            AppState::Suspended => ("common.status.suspended", Tone::Bad),
            AppState::AwaitingUserInput => ("common.status.awaiting_input", Tone::Busy),
            AppState::Stopped | AppState::Undefined => ("common.status.stopped", Tone::Off),
            _ => ("common.status.unknown", Tone::Off),
        }
    };
    (t!(key).into_owned(), tone)
}

/// A status: a small colored dot and the state.
pub fn pill(cx: &App, label: &str, tone: Tone) -> Div {
    let t = Theme::of(cx);
    let color = match tone {
        Tone::Ok => t.success,
        Tone::Busy => crate::theme::warning(),
        Tone::Bad => t.danger,
        Tone::Off => t.muted,
    };
    div()
        .flex_row()
        .items_center()
        .gap(6.)
        .child(div().w(px(6.)).h(px(6.)).rounded(3.).bg(color))
        .child(text(label.to_string()).text_size(12.).text_color(t.muted))
}

/// `11.8` with the UI language's decimal separator (`11,8` in French).
fn decimal(v: f64) -> String {
    format!("{v:.1}").replace('.', &t!("common.units.decimal_separator"))
}

/// A percentage: `42 %` in French, `42%` in English.
pub fn percent(v: f64) -> String {
    t!("common.percent", n = format!("{v:.0}")).into_owned()
}

/// `12042 MB` → `11,8 Go` (`11.8 GB` in English).
pub fn mb(v: f64) -> String {
    if v >= 1024. {
        format!("{} {}", decimal(v / 1024.), t!("common.units.gb"))
    } else {
        format!("{v:.0} {}", t!("common.units.mb"))
    }
}

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = [
        "common.units.b",
        "common.units.kb",
        "common.units.mb",
        "common.units.gb",
        "common.units.tb",
    ];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024. && u < UNITS.len() - 1 {
        v /= 1024.;
        u += 1;
    }
    if u == 0 {
        format!("{n} {}", t!(UNITS[0]))
    } else {
        format!("{} {}", decimal(v), t!(UNITS[u]))
    }
}

/// `0:11:15:31` (d:h:m:s) → `11 h 15 min` (`11h 15m` in English).
pub fn uptime(s: &str) -> String {
    let parts: Vec<u64> = s.split([':', '.']).filter_map(|p| p.parse().ok()).collect();
    let (d, h, m) = match parts.as_slice() {
        [d, h, m, _s, ..] => (*d, *h, *m),
        [h, m, _s] => (0, *h, *m),
        _ => return s.to_string(),
    };
    match (d, h) {
        (0, 0) => t!("common.uptime.minutes", m = m),
        (0, h) => t!("common.uptime.hours", h = h, m = format!("{m:02}")),
        (d, h) => t!("common.uptime.days", d = d, h = h),
    }
    .into_owned()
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

/// Underlined tabs on a hairline.
pub fn segmented<T: 'static>(
    cx: &Context<T>,
    labels: &[&str],
    selected: usize,
    on_pick: impl Fn(&mut T, usize) + Clone + 'static,
) -> Div {
    let t = Theme::of(cx);
    let mut row = div().flex_row().gap(20.).border_bottom(1., t.border);
    for (i, label) in labels.iter().enumerate() {
        let on = i == selected;
        let pick = on_pick.clone();
        row = row.child(
            div()
                .py(8.)
                .mb(-1.)
                .cursor(Cursor::Pointer)
                .border_bottom(2., if on { t.text } else { rgba(0x000000, 0.) })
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
        .rounded(12.)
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
    let color = if load > 0.9 {
        t.danger
    } else if load > 0.75 {
        crate::theme::warning()
    } else {
        adaptive(rgb(0x82828D), rgb(0x777782))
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
                .child(text(value).text_size(12.).medium().tabular_nums()),
        )
        .child(
            div().h(px(3.)).rounded(2.).bg(t.border).flex_row().child(
                div()
                    .h(px(3.))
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

    fn inst(state: AppState, running: bool) -> Instance {
        Instance {
            id: "a".into(),
            app_state: state,
            running,
            ..Default::default()
        }
    }

    /// The panel's list lags: an action shows at once and stays until the
    /// list (or the instance itself) moves away from where it was.
    #[test]
    fn actions_show_before_the_list_catches_up() {
        let now = Instant::now();
        let mut c = Conn {
            instances: vec![inst(AppState::Stopped, true)],
            ..Default::default()
        };
        let pending = |action, from| Pending {
            action,
            from,
            at: now,
        };
        c.pending.insert(
            "a".into(),
            pending(Action::Start, (AppState::Stopped, true)),
        );
        settle(&mut c);
        assert_eq!(shown_in(&c, &c.instances[0], now).0, AppState::Starting);
        c.instances = vec![inst(AppState::Ready, true)];
        settle(&mut c);
        assert!(c.pending.is_empty());
        assert_eq!(shown_in(&c, &c.instances[0], now).0, AppState::Ready);

        // Restart: the stale list still says Ready, the instance says Stopping.
        c.pending.insert(
            "a".into(),
            pending(Action::Restart, (AppState::Ready, true)),
        );
        settle(&mut c);
        assert_eq!(shown_in(&c, &c.instances[0], now).0, AppState::Restarting);
        c.live.insert("a".into(), (AppState::Stopping, now));
        settle(&mut c);
        assert_eq!(shown_in(&c, &c.instances[0], now).0, AppState::Stopping);
        // Then the instance's word gets old: the list again.
        let later = now + LIVE_FOR + Duration::from_secs(1);
        assert_eq!(shown_in(&c, &c.instances[0], later).0, AppState::Ready);
    }

    /// The only test that changes the (process-wide) locale: French, then English.
    #[test]
    fn formats() {
        rust_i18n::set_locale("fr");
        assert_eq!(mb(512.), "512 Mo");
        assert_eq!(mb(12042.), "11,8 Go");
        assert_eq!(bytes(10), "10 o");
        assert_eq!(bytes(1536), "1,5 Ko");
        assert_eq!(uptime("0:11:15:31"), "11 h 15 min");
        assert_eq!(uptime("0:11:05:31"), "11 h 05 min");
        assert_eq!(uptime("0:00:05:00"), "5 min");
        assert_eq!(uptime("2:03:00:00"), "2 j 3 h");
        assert_eq!(percent(41.6), "42 %");
        assert_eq!(state_label(AppState::Ready, true).0, "En ligne");

        rust_i18n::set_locale("en");
        assert_eq!(mb(512.), "512 MB");
        assert_eq!(mb(12042.), "11.8 GB");
        assert_eq!(bytes(10), "10 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(uptime("0:11:15:31"), "11h 15m");
        assert_eq!(uptime("0:11:05:31"), "11h 05m");
        assert_eq!(uptime("0:00:05:00"), "5m");
        assert_eq!(uptime("2:03:00:00"), "2d 3h");
        assert_eq!(percent(41.6), "42%");
        assert_eq!(state_label(AppState::Ready, true).0, "Online");
    }
}
