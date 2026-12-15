//! One server: a header (state, address, gauges, start/stop) and four
//! sections: console, files, settings, backups. The header and the console
//! follow the server through `Core/GetUpdates`, every 1.5 seconds.

use crate::backups::Backups;
use crate::console::Console;
use crate::files::Files;
use crate::instances::Action;
use crate::login;
use crate::settings::Settings;
use crate::state::{self, Conn};
use amp_client::{Error, Instance, InstanceApi, Status};
use prism::Alert;
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Console,
    Files,
    Settings,
    Backups,
}

const SECTIONS: [(Section, &str); 4] = [
    (Section::Console, "Console"),
    (Section::Files, "Fichiers"),
    (Section::Settings, "Réglages"),
    (Section::Backups, "Sauvegardes"),
];

struct Parts {
    api: InstanceApi,
    console: Entity<Console>,
    files: Entity<Files>,
    settings: Entity<Settings>,
    backups: Entity<Backups>,
}

pub struct InstanceScreen {
    id: String,
    inst: Option<Instance>,
    status: Option<Status>,
    parts: Option<Parts>,
    section: Section,
    error: Option<String>,
    busy: bool,
}

impl InstanceScreen {
    pub fn new(id: String, cx: &mut Context<Self>) -> Self {
        let inst = state::cached_instance(cx, &id);
        let me = InstanceScreen {
            id,
            inst,
            status: None,
            parts: None,
            section: Section::Console,
            error: None,
            busy: false,
        };
        // Development only: start on another section (PANELKIT_DEV_SECTION=1..3).
        #[cfg(debug_assertions)]
        let me = {
            let mut me = me;
            if let Some(i) = std::env::var("PANELKIT_DEV_SECTION")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
            {
                me.section = SECTIONS.get(i).map(|s| s.0).unwrap_or(Section::Console);
            }
            me
        };
        cx.spawn(async move |this, cx| {
            let mut ticks = 0u32;
            loop {
                let Some(panel) = cx.update(|app| state::panel(app)) else {
                    return;
                };
                let Some(api) =
                    cx.update_entity(&this, |s, _| s.parts.as_ref().map(|p| p.api.clone()))
                else {
                    return;
                };
                // The instance record (running, endpoints) every 5 polls, or until known.
                let need_record = ticks.is_multiple_of(4)
                    || cx
                        .update_entity(&this, |s, _| s.inst.is_none())
                        .unwrap_or(false);
                if need_record {
                    let p = panel.clone();
                    let rec = cx.background(move || p.instances()).await;
                    let alive = cx.update_entity(&this, |s, cx| match rec {
                        Ok(list) => {
                            cx.update_global(|c: &mut Conn| c.instances = list.clone());
                            s.inst = list.into_iter().find(|i| i.id == s.id);
                            if s.inst.is_none() {
                                s.error = Some("Ce serveur n'existe plus.".into());
                            }
                        }
                        Err(Error::Unauthorized) => login::sign_out(cx),
                        Err(e) => s.error = Some(state::describe(&e)),
                    });
                    if alive.is_none() {
                        return;
                    }
                }
                match api {
                    Some(api) => {
                        let res = cx.background(move || api.updates()).await;
                        let alive = cx.update_entity(&this, |s, cx| match res {
                            Ok(up) => {
                                s.error = None;
                                s.status = Some(up.status.clone());
                                if !up.console_entries.is_empty()
                                    && let Some(p) = &s.parts
                                {
                                    p.console.update(cx, |c, cx| c.push(up.console_entries, cx));
                                }
                            }
                            Err(e) => {
                                // The instance went down (stopped from elsewhere): open it again later.
                                s.status = None;
                                s.parts = None;
                                s.error = Some(state::describe(&e));
                            }
                        });
                        if alive.is_none() {
                            return;
                        }
                    }
                    None => {
                        let inst = cx.update_entity(&this, |s, _| s.inst.clone()).flatten();
                        if let Some(inst) = inst.filter(|i| i.running) {
                            let p = panel.clone();
                            let opened = cx.background(move || p.open_instance(&inst)).await;
                            let opened_ok = cx.update_entity(&this, |s, cx| match opened {
                                Ok(api) => {
                                    s.error = None;
                                    s.parts = Some(Parts {
                                        console: cx.new(|cx| Console::new(api.clone(), cx)),
                                        files: cx.new(|cx| Files::new(api.clone(), cx)),
                                        settings: cx.new(|cx| Settings::new(api.clone(), cx)),
                                        backups: cx.new(|cx| Backups::new(api.clone(), cx)),
                                        api,
                                    });
                                    true
                                }
                                Err(e) => {
                                    s.error = Some(state::describe(&e));
                                    false
                                }
                            });
                            match opened_ok {
                                None => return,
                                // Opened: poll right away. Failed: wait like any other tick.
                                Some(true) => continue,
                                Some(false) => {}
                            }
                        }
                    }
                }
                ticks = ticks.wrapping_add(1);
                cx.sleep(Duration::from_millis(1500)).await;
            }
        })
        .cancel_on_release();
        me
    }

    fn act(&mut self, what: Action, cx: &mut Context<Self>) {
        let (Some(panel), Some(inst)) = (state::panel(cx), self.inst.clone()) else {
            return;
        };
        self.busy = true;
        state::run_bg(
            cx,
            move || what.run(&panel, &inst),
            move |s, r, cx| {
                s.busy = false;
                match r {
                    Ok(()) => state::toast_ok(cx, what.done()),
                    Err(e) => state::toast_error(cx, state::describe(&e)),
                }
            },
        );
    }

    fn kill(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.parts.as_ref().map(|p| p.api.clone()) else {
            return;
        };
        state::run_bg(
            cx,
            move || api.kill(),
            |_, r, cx| match r {
                Ok(()) => state::toast_ok(cx, "Serveur coupé net"),
                Err(e) => state::toast_error(cx, state::describe(&e)),
            },
        );
    }

    fn update_game(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.parts.as_ref().map(|p| p.api.clone()) else {
            return;
        };
        state::run_bg(
            cx,
            move || api.update_app(),
            |_, r, cx| match r {
                Ok(()) => state::toast_ok(cx, "Mise à jour du jeu lancée"),
                Err(e) => state::toast_error(cx, state::describe(&e)),
            },
        );
    }

    fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(inst) = self.inst.clone() else {
            return;
        };
        let name = inst.label().to_string();
        cx.show_alert(
            Alert::new(format!("Supprimer « {name} » ?"))
                .message("Le serveur, son monde et tous ses fichiers seront effacés du VPS. Fais une sauvegarde et télécharge-la avant si tu veux les garder. Impossible d'annuler.")
                .destructive(
                    "Supprimer définitivement",
                    Rc::new(move |_: &ClickEvent, app: &mut App| {
                        let Some(panel) = state::panel(app) else { return };
                        let name = inst.instance_name.clone();
                        app.spawn(async move |cx| {
                            let r = cx.background(move || panel.delete_instance(&name)).await;
                            cx.update(|app| match r {
                                Ok(()) => {
                                    state::toast_ok(app, "Suppression lancée");
                                    app.navigate_root("/servers");
                                }
                                Err(e) => state::toast_error(app, state::describe(&e)),
                            });
                        });
                    }),
                )
                .cancel("Annuler"),
        );
    }
}

impl Render for InstanceScreen {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let title = self
            .inst
            .as_ref()
            .map(|i| i.label().to_string())
            .unwrap_or_else(|| "Serveur".into());
        let Some(inst) = self.inst.clone() else {
            let mut b = div().items_center().p(40.).gap(12.);
            b = match &self.error {
                Some(e) => b.child(text(e.clone()).text_size(14.).text_color(t.danger)),
                None => b.child(ui::spinner().label("Chargement…")),
            };
            return screen(title).bg(t.background).child(b);
        };
        let state_now = self
            .status
            .as_ref()
            .map(|s| s.state)
            .unwrap_or(inst.app_state);
        let (label, tone) = state::state_label(state_now, inst.running);
        let running = inst.running && state_now.is_running();
        let busy = self.busy || state_now.is_transitioning();

        // Header: name, state, address, actions.
        let mut actions = div().flex_row().flex_wrap().items_center().gap(8.).mr(-8.);
        if running {
            actions = actions
                .child(
                    ui::button("Arrêter")
                        .secondary()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, cx| this.act(Action::Stop, cx))),
                )
                .child(
                    ui::button("Redémarrer")
                        .secondary()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, cx| this.act(Action::Restart, cx))),
                );
        } else {
            actions = actions.child(
                ui::button(if inst.running {
                    "Démarrer"
                } else {
                    "Allumer l'instance"
                })
                .disabled(busy)
                .on_click(cx.listener(|this, _, cx| this.act(Action::Start, cx))),
            );
        }
        let more = prism::Menu::new()
            .item(
                prism::MenuItem::new("Mettre à jour le jeu")
                    .on_select(cx.listener(|this, _, cx| this.update_game(cx))),
            )
            .item(
                prism::MenuItem::new("Couper net (sans sauvegarder)")
                    .on_select(cx.listener(|this, _, cx| this.kill(cx))),
            )
            .separator()
            .item(
                prism::MenuItem::new("Supprimer le serveur…")
                    .destructive()
                    .on_select(cx.listener(|this, _, cx| this.confirm_delete(cx))),
            );
        actions = actions.child(crate::theme::menu_button(cx, "Plus…", true).on_click_menu(more));

        let narrow = matches!(self.section, Section::Settings | Section::Backups);
        let mut header = div().gap(12.).when(narrow, |d| d.max_w(px(880.))).child(
            div()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(12.)
                .child(
                    div()
                        .gap(4.)
                        .child(
                            div()
                                .flex_row()
                                .items_center()
                                .gap(10.)
                                .child(text(inst.label().to_string()).text_size(20.).semibold())
                                .child(state::pill(cx, label, tone)),
                        )
                        .child(
                            text(match &self.status {
                                Some(s) if running && !s.uptime.is_empty() => format!(
                                    "{} · en ligne depuis {}",
                                    inst.module,
                                    state::uptime(&s.uptime)
                                ),
                                _ => inst.module.clone(),
                            })
                            .text_size(13.)
                            .text_color(t.muted),
                        ),
                )
                .child(actions),
        );
        let endpoints: Vec<Element> = inst
            .application_endpoints
            .iter()
            .filter(|e| !e.endpoint.is_empty())
            .map(|e| {
                div()
                    .flex_row()
                    .items_center()
                    .gap(8.)
                    .child(
                        text(
                            e.display_name
                                .replace("Minecraft Server Address", "Adresse du jeu")
                                .replace("SFTP Server", "SFTP"),
                        )
                        .text_size(12.)
                        .text_color(t.muted),
                    )
                    .child(text(e.endpoint.clone()).font_mono().text_size(13.))
                    .child(
                        ui::button("Copier")
                            .small()
                            .ghost()
                            .copy_on_click(e.endpoint.clone()),
                    )
                    .into_element()
            })
            .collect();
        if !endpoints.is_empty() {
            header = header.child(
                div()
                    .flex_row()
                    .flex_wrap()
                    .gap_x(24.)
                    .gap_y(4.)
                    .children(endpoints),
            );
        }
        if let Some(s) = self.status.as_ref().filter(|_| running) {
            let mut g = div().flex_row().flex_wrap().gap(20.).max_w(px(880.));
            if let Some(m) = s.cpu() {
                g = g.child(state::gauge(
                    cx,
                    "CPU",
                    format!("{:.0} %", m.raw_value),
                    m.fraction(),
                ));
            }
            if let Some(m) = s.memory() {
                g = g.child(state::gauge(
                    cx,
                    "RAM",
                    format!("{} / {}", state::mb(m.raw_value), state::mb(m.max_value)),
                    m.fraction(),
                ));
            }
            if let Some(m) = s.players() {
                g = g.child(state::gauge(
                    cx,
                    "Joueurs",
                    format!("{:.0} / {:.0}", m.raw_value, m.max_value),
                    m.fraction(),
                ));
            }
            if let Some(m) = s.metrics.get("TPS") {
                g = g.child(state::gauge_good(
                    cx,
                    "TPS",
                    format!("{:.0} / {:.0}", m.raw_value, m.max_value),
                    m.fraction(),
                ));
            }
            header = header.child(g);
        }
        if let Some(e) = &self.error {
            header = header.child(text(e.clone()).text_size(13.).text_color(t.danger));
        }

        let index = SECTIONS
            .iter()
            .position(|(s, _)| *s == self.section)
            .unwrap_or(0);
        let labels: Vec<&str> = SECTIONS.iter().map(|(_, l)| *l).collect();
        let tabs = state::segmented(cx, &labels, index, |this: &mut InstanceScreen, i| {
            if let Some((s, _)) = SECTIONS.get(i) {
                this.section = *s;
            }
        });

        let content: Element = match &self.parts {
            Some(p) => match self.section {
                Section::Console => p.console.into_element(),
                Section::Files => p.files.into_element(),
                Section::Settings => p.settings.into_element(),
                Section::Backups => p.backups.into_element(),
            },
            None if !inst.running => state::card(&t)
                .items_center()
                .gap(10.)
                .p(28.)
                .child(text("L'instance est éteinte").text_size(17.).semibold())
                .child(text("Allume-la pour voir la console, les fichiers, les réglages et les sauvegardes.").text_size(14.).text_color(t.muted))
                .into_element(),
            None => div().items_center().p(30.).child(ui::spinner().label("Connexion au serveur…")).into_element(),
        };

        screen(title).bg(t.background).child(
            div()
                .flex_1()
                .p(24.)
                .gap(12.)
                .child(header)
                .child(tabs)
                .child(div().flex_1().child(content)),
        )
    }
}
