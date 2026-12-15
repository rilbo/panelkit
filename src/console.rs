//! The live console: the last lines of the server log, and a field to type
//! commands. Lines arrive from the instance screen's poll ([`Console::push`]).

use crate::state;
use amp_client::{ConsoleEntry, InstanceApi};
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};

/// Lines kept in memory (older ones drop off).
const MAX_LINES: usize = 800;

/// Commands offered as one-click shortcuts (Minecraft-style; harmless elsewhere).
const SHORTCUTS: [(&str, &str); 4] = [
    ("Joueurs en ligne", "list"),
    ("Sauvegarder le monde", "save-all"),
    ("Whitelist", "whitelist list"),
    ("Recharger la whitelist", "whitelist reload"),
];

pub struct Console {
    api: InstanceApi,
    lines: Vec<ConsoleEntry>,
    draft: String,
    history: Vec<String>,
    history_pos: Option<usize>,
    follow: bool,
    filter: String,
}

impl Console {
    pub fn new(api: InstanceApi, cx: &mut Context<Self>) -> Self {
        // AMP has no console history: show the end of the server log instead
        // (Minecraft's logs/latest.log; nothing for games without it).
        let a = api.clone();
        state::run_bg(
            cx,
            move || a.tail("logs/latest.log", 48 * 1024),
            |c, r, cx| {
                if let Ok(lines) = r {
                    let old: Vec<ConsoleEntry> = lines
                        .into_iter()
                        .map(|l| ConsoleEntry {
                            timestamp: String::new(),
                            source: String::new(),
                            kind: "Log".into(),
                            contents: l,
                        })
                        .collect();
                    let live = std::mem::take(&mut c.lines);
                    c.lines = old;
                    c.push(live, cx);
                }
            },
        );
        Console {
            api,
            lines: Vec::new(),
            draft: String::new(),
            history: Vec::new(),
            history_pos: None,
            follow: true,
            filter: String::new(),
        }
    }

    pub fn push(&mut self, entries: Vec<ConsoleEntry>, cx: &mut Context<Self>) {
        self.lines.extend(entries);
        if self.lines.len() > MAX_LINES {
            let extra = self.lines.len() - MAX_LINES;
            self.lines.drain(..extra);
        }
        if self.follow {
            cx.scroll_to("console-log", 0., f32::MAX, false);
        }
    }

    fn send(&mut self, command: String, cx: &mut Context<Self>) {
        let command = command.trim().trim_start_matches('/').to_string();
        if command.is_empty() {
            return;
        }
        if self.history.last() != Some(&command) {
            self.history.push(command.clone());
        }
        self.history_pos = None;
        self.follow = true;
        self.lines.push(ConsoleEntry {
            timestamp: String::new(),
            source: "PanelKit".into(),
            kind: "Input".into(),
            contents: format!("> {command}"),
        });
        let api = self.api.clone();
        state::run_bg(
            cx,
            move || api.send_console(&command),
            |_, r, cx| {
                if let Err(e) = r {
                    state::toast_error(cx, state::describe(&e));
                }
            },
        );
        cx.scroll_to("console-log", 0., f32::MAX, false);
    }

    fn recall(&mut self, older: bool) {
        if self.history.is_empty() {
            return;
        }
        let last = self.history.len() - 1;
        let pos = match (self.history_pos, older) {
            (None, true) => Some(last),
            (None, false) => None,
            (Some(0), true) => Some(0),
            (Some(p), true) => Some(p - 1),
            (Some(p), false) if p >= last => None,
            (Some(p), false) => Some(p + 1),
        };
        self.history_pos = pos;
        self.draft = pos.map(|p| self.history[p].clone()).unwrap_or_default();
    }
}

impl Render for Console {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let q = self.filter.to_lowercase();
        let rows: Vec<Element> = self
            .lines
            .iter()
            .filter(|l| q.is_empty() || l.contents.to_lowercase().contains(&q))
            .map(|l| {
                let color = match l.kind.as_str() {
                    "Input" => t.accent,
                    "Log" if l.contents.contains("WARN") => rgb(0xB45309),
                    "Log" if l.contents.contains("ERROR") => rgb(0xB91C1C),
                    "Log" => rgb(0x8A8A93),
                    "Error" => t.danger,
                    "Chat" => rgb(0x38BDF8),
                    "Join" | "Leave" => rgb(0x22C55E),
                    _ if l.contents.contains("WARN") => rgb(0xF59E0B),
                    _ if l.contents.contains("ERROR") => t.danger,
                    _ => rgb(0xD4D4D8),
                };
                let line = if l.kind == "Chat" && !l.source.is_empty() {
                    format!("<{}> {}", l.source, l.contents)
                } else {
                    l.contents.clone()
                };
                text(line)
                    .font_mono()
                    .text_size(12.)
                    .text_color(color)
                    .into_element()
            })
            .collect();
        let empty = rows.is_empty();
        let log = scroll()
            .id("console-log")
            .flex_1()
            .min_h(px(240.))
            .p(12.)
            .gap(2.)
            .rounded(10.)
            .bg(rgb(0x0B0B10))
            .when(empty, |s| {
                s.child(
                    text("Les nouvelles lignes du serveur apparaissent ici. Tape une commande en bas (sans le /).")
                        .font_mono()
                        .text_size(12.)
                        .text_color(rgb(0x71717A)),
                )
            })
            .children(rows);

        let shortcuts: Vec<Element> = SHORTCUTS
            .iter()
            .map(|(label, cmd)| {
                let cmd = cmd.to_string();
                ui::button(*label)
                    .small()
                    .secondary()
                    .hint(format!("Envoie « {cmd} »"))
                    .on_click(cx.listener(move |this, _, cx| this.send(cmd.clone(), cx)))
                    .into_element()
            })
            .collect();

        div()
            .flex_1()
            .gap(10.)
            .child(
                div()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(8.)
                    .children(shortcuts)
                    .child(div().flex_1())
                    .child(
                        text_input()
                            .w(px(200.))
                            .value(self.filter.clone())
                            .placeholder("Filtrer les lignes")
                            .leading_icon("magnifyingglass")
                            .on_input(
                                cx.listener(|this, e: &InputEvent, _| {
                                    this.filter = e.value.clone()
                                }),
                            ),
                    )
                    .child(
                        ui::switch("Défilement auto", self.follow).on_change(cx.listener(
                            |this, e: &ChangeEvent, cx| {
                                this.follow = e.checked();
                                if this.follow {
                                    cx.scroll_to("console-log", 0., f32::MAX, false);
                                }
                            },
                        )),
                    )
                    .child(
                        ui::button("Effacer")
                            .small()
                            .ghost()
                            .on_click(cx.listener(|this, _, _| this.lines.clear())),
                    ),
            )
            .child(log)
            .child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(8.)
                    .child(
                        text_input()
                            .flex_1()
                            .font_mono()
                            .value(self.draft.clone())
                            .placeholder("Commande, ex. whitelist add Pseudo")
                            .capitalize(Capitalize::None)
                            .autocorrect(false)
                            .return_key(ReturnKey::Send)
                            .on_input(
                                cx.listener(|this, e: &InputEvent, _| this.draft = e.value.clone()),
                            )
                            .on_key_down(cx.listener(
                                |this, e: &KeyEvent, _| match e.key.as_str() {
                                    "ArrowUp" => this.recall(true),
                                    "ArrowDown" => this.recall(false),
                                    _ => {}
                                },
                            ))
                            .on_submit(cx.listener(|this, _, cx| {
                                let cmd = std::mem::take(&mut this.draft);
                                this.send(cmd, cx);
                            })),
                    )
                    .child(ui::button("Envoyer").on_click(cx.listener(|this, _, cx| {
                        let cmd = std::mem::take(&mut this.draft);
                        this.send(cmd, cx);
                    }))),
            )
    }
}
