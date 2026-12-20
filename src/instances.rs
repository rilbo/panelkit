//! The server list: one card per instance, refreshed every 5 seconds (1.5 while
//! one starts or stops). A click on a card opens the instance; its buttons
//! start, stop or restart it and copy its address.

use crate::login;
use crate::state::{self, Conn};
use amp_client::{AppState, Instance, Panel};
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};
use rust_i18n::t;
use std::collections::HashSet;
use std::time::Duration;

pub struct Instances {
    list: Vec<Instance>,
    loaded: bool,
    error: Option<String>,
    /// Instances with an action in flight (their buttons wait).
    busy: HashSet<String>,
}

impl Instances {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = cx
            .try_global::<Conn>()
            .map(|c| c.instances.clone())
            .unwrap_or_default();
        cx.spawn(async move |this, cx| {
            loop {
                let Some(panel) = cx.update(|app| state::panel(app)) else {
                    return;
                };
                let res = cx.background(move || panel.instances()).await;
                // Every 1.5 s while something starts or stops, else every 5 s.
                let Some(moving) = cx.update_entity(&this, |s, cx| {
                    s.apply(res, cx);
                    s.list
                        .iter()
                        .any(|i| state::shown(cx, i).0.is_transitioning())
                }) else {
                    return;
                };
                cx.sleep(if moving {
                    Duration::from_millis(1500)
                } else {
                    Duration::from_secs(5)
                })
                .await;
            }
        })
        .cancel_on_release();
        Instances {
            loaded: !list.is_empty(),
            list,
            error: None,
            busy: HashSet::new(),
        }
    }

    fn apply(&mut self, res: Result<Vec<Instance>, amp_client::Error>, cx: &mut Context<Self>) {
        self.loaded = true;
        match res {
            Ok(list) => {
                self.error = None;
                state::saw_list(cx, list.clone());
                self.list = list;
            }
            Err(amp_client::Error::Unauthorized) => login::sign_out(cx),
            Err(e) => self.error = Some(state::describe(&e)),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = state::panel(cx) else {
            return;
        };
        state::run_bg(cx, move || panel.instances(), |s, r, cx| s.apply(r, cx));
    }

    fn act(&mut self, inst: Instance, what: Action, cx: &mut Context<Self>) {
        let Some(panel) = state::panel(cx) else {
            return;
        };
        self.busy.insert(inst.id.clone());
        state::begin(cx, &inst, what);
        let id = inst.id.clone();
        state::run_bg(
            cx,
            move || what.run(&panel, &inst),
            move |s, r, cx| {
                s.busy.remove(&id);
                match r {
                    Ok(()) => state::toast_ok(cx, what.done()),
                    Err(e) => {
                        state::cancel(cx, &id);
                        state::toast_error(cx, state::describe(&e));
                    }
                }
                s.refresh(cx);
            },
        );
    }
}

#[derive(Clone, Copy)]
pub enum Action {
    Start,
    Stop,
    Restart,
}

impl Action {
    pub fn run(self, panel: &Panel, inst: &Instance) -> Result<(), amp_client::Error> {
        match self {
            Action::Start => state::start_game(panel, inst),
            Action::Stop => state::stop_game(panel, inst),
            Action::Restart => state::restart_game(panel, inst),
        }
    }

    /// The state to show while the panel catches up.
    pub fn leads_to(self) -> AppState {
        match self {
            Action::Start => AppState::Starting,
            Action::Stop => AppState::Stopping,
            Action::Restart => AppState::Restarting,
        }
    }

    pub fn done(self) -> String {
        match self {
            Action::Start => t!("servers.start_requested"),
            Action::Stop => t!("servers.stop_requested"),
            Action::Restart => t!("servers.restart_requested"),
        }
        .into_owned()
    }
}

impl Render for Instances {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let host = state::panel(cx).map(|p| p.origin()).unwrap_or_default();
        let mut body = scroll().p(24.).gap(20.).child(
            div()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(12.)
                .child(
                    div()
                        .gap(2.)
                        .child(text(t!("servers.title")).text_size(20.).semibold())
                        .child(
                            text(host.replace("https://", ""))
                                .text_size(13.)
                                .text_color(t.muted),
                        ),
                )
                .child(
                    div()
                        .flex_row()
                        .gap(8.)
                        .items_center()
                        .child(
                            crate::theme::icon_button(cx, "arrow.clockwise", &t!("common.refresh"))
                                .on_click(cx.listener(|this, _, cx| this.refresh(cx))),
                        )
                        .child(
                            crate::theme::icon_button(cx, "gearshape", &t!("prefs.title"))
                                .accessibility_role(Role::Link)
                                .link("/preferences"),
                        )
                        .child(ui::button(t!("servers.new")).link("/servers/new")),
                ),
        );
        if let Some(err) = &self.error {
            body = body.child(
                state::card(&t).child(text(err.clone()).text_color(t.danger).text_size(14.)),
            );
        }
        if !self.loaded {
            body = body.child(
                div()
                    .items_center()
                    .p(40.)
                    .child(ui::spinner().label(t!("servers.loading"))),
            );
        } else if self.list.is_empty() && self.error.is_none() {
            body = body.child(
                state::card(&t)
                    .items_center()
                    .gap(10.)
                    .p(32.)
                    .child(text(t!("servers.empty_title")).text_size(18.).semibold())
                    .child(
                        text(t!("servers.empty_body"))
                            .text_size(14.)
                            .text_color(t.muted),
                    )
                    .child(ui::button(t!("servers.create")).link("/servers/new")),
            );
        } else {
            let cards: Vec<Element> = self.list.iter().map(|i| self.card(i, cx)).collect();
            body = body.child(
                div()
                    .grid()
                    .grid_cols(vec![auto_fill(minmax(px(320.), fr(1.)))])
                    .gap(16.)
                    .children(cards),
            );
        }
        screen(t!("servers.title"))
            .bare()
            .bg(t.background)
            .child(body)
    }
}

impl Instances {
    fn card(&self, inst: &Instance, cx: &mut Context<Self>) -> Element {
        let t = Theme::of(cx);
        let (state_now, on) = state::shown(cx, inst);
        let (label, tone) = state::state_label(state_now, on);
        let busy = self.busy.contains(&inst.id) || state_now.is_transitioning();
        let game = inst.game().to_string();
        let mut gauges = div().flex_row().gap(14.);
        if on {
            if let Some(m) = inst.metrics.get("CPU Usage") {
                gauges = gauges.child(state::gauge(
                    cx,
                    &t!("common.gauge.cpu"),
                    state::percent(m.raw_value),
                    m.fraction(),
                ));
            }
            if let Some(m) = inst.metrics.get("Memory Usage") {
                gauges = gauges.child(state::gauge(
                    cx,
                    &t!("common.gauge.ram"),
                    state::mb(m.raw_value),
                    m.fraction(),
                ));
            }
            if let Some(m) = inst.metrics.get("Active Users") {
                gauges = gauges.child(state::gauge(
                    cx,
                    &t!("common.gauge.players"),
                    format!("{:.0}/{:.0}", m.raw_value, m.max_value),
                    m.fraction(),
                ));
            }
        }
        let path = format!("/servers/{}", inst.id);
        let (i1, i2, i3) = (inst.clone(), inst.clone(), inst.clone());
        let running = on && state_now.is_running();
        // Ghost buttons first: pull them left so their label lines up with the
        // card text. A filled Start button keeps its edge on the card padding.
        let mut actions = div()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(4.)
            .when(running, |d| d.ml(-8.));
        if running {
            actions = actions
                .child(
                    ui::button(t!("common.stop"))
                        .ghost()
                        .small()
                        .disabled(busy)
                        .on_click(
                            cx.listener(move |this, _, cx| this.act(i1.clone(), Action::Stop, cx)),
                        ),
                )
                .child(
                    ui::button(t!("common.restart"))
                        .ghost()
                        .small()
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, cx| {
                            this.act(i2.clone(), Action::Restart, cx)
                        })),
                );
        } else {
            actions = actions.child(
                ui::button(t!("common.start"))
                    .small()
                    .disabled(busy)
                    .on_click(
                        cx.listener(move |this, _, cx| this.act(i3.clone(), Action::Start, cx)),
                    ),
            );
        }
        // The whole card opens the instance; its buttons (Start, Copy…) keep
        // their own click.
        let hover = crate::theme::field_border();
        let mut card = state::card(&t)
            .gap(14.)
            .cursor(Cursor::Pointer)
            .hover(move |s| s.border_color(hover))
            .accessibility_hint(t!("servers.open_hint"))
            .on_click(navigate_to(path))
            .child(
                div()
                    .flex_row()
                    .items_start()
                    .justify_between()
                    .gap(8.)
                    .child(
                        div()
                            .flex_1()
                            .gap(2.)
                            .child(
                                text(inst.label().to_string())
                                    .text_size(15.)
                                    .semibold()
                                    .truncate(),
                            )
                            .child(text(game).text_size(13.).text_color(t.muted)),
                    )
                    .child(state::pill(cx, &label, tone)),
            );
        if let Some(addr) = inst.game_address() {
            card = card.child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(8.)
                    .mr(-8.)
                    .child(
                        text(addr.to_string())
                            .font_mono()
                            .text_size(13.)
                            .flex_1()
                            .truncate(),
                    )
                    .child(state::copy_button(cx, addr)),
            );
        }
        card.child(gauges).child(actions).into_element()
    }
}
