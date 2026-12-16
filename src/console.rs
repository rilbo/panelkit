//! The live console: the last lines of the server log, and a field to type
//! commands. Lines arrive from the instance screen's poll ([`Console::push`]).

use crate::state;
use amp_client::{ConsoleEntry, InstanceApi};
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};
use rust_i18n::t;
use std::time::Duration;

/// Lines kept in memory (older ones drop off).
const MAX_LINES: usize = 800;

/// Commands offered as one-click shortcuts (Minecraft-style; harmless elsewhere):
/// label key, command.
const SHORTCUTS: [(&str, &str); 4] = [
    ("console.shortcut.players", "list"),
    ("console.shortcut.save", "save-all"),
    ("console.shortcut.whitelist", "whitelist list"),
    ("console.shortcut.reload_whitelist", "whitelist reload"),
];

/// One console line: set, so every platform measures what it draws (Windows
/// measured them about 2 pt short, and the end stayed out of reach).
const LINE_HEIGHT: f32 = 16.;

/// When the console follows the end a second time after new lines.
const FOLLOW_AGAIN: Duration = Duration::from_millis(150);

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
                    "Input" => adaptive(rgb(0x6E56CF), rgb(0xB39DFF)),
                    _ if l.contents.contains("ERROR") => t.danger,
                    _ if l.contents.contains("WARN") => crate::theme::warning(),
                    "Log" => adaptive(rgb(0x51515C), rgb(0xA9A9B4)),
                    "Error" => t.danger,
                    "Chat" => adaptive(rgb(0x0369A1), rgb(0x38BDF8)),
                    "Join" | "Leave" => t.success,
                    _ => t.text,
                };
                let line = if l.kind == "Chat" && !l.source.is_empty() {
                    format!("<{}> {}", l.source, l.contents)
                } else {
                    l.contents.clone()
                };
                // Plain server lines: the "[time] [thread/LEVEL] [logger]: " prefix
                // recedes so the message reads first.
                let plain = matches!(l.kind.as_str(), "Log" | "Console")
                    && !l.contents.contains("ERROR")
                    && !l.contents.contains("WARN");
                if let Some(i) = line.rfind("]: ").filter(|_| plain) {
                    let (head, msg) = line.split_at(i + 3);
                    return rich_text([
                        span(head.to_string())
                            .font_mono()
                            .text_size(12.)
                            .text_color(adaptive(rgb(0x74747F), rgb(0x81818D))),
                        span(msg.to_string())
                            .font_mono()
                            .text_size(12.)
                            .text_color(t.text),
                    ])
                    .font_mono()
                    .text_size(12.)
                    .line_height(px(LINE_HEIGHT))
                    .into_element();
                }
                text(line)
                    .font_mono()
                    .text_size(12.)
                    .line_height(px(LINE_HEIGHT))
                    .text_color(color)
                    .into_element()
            })
            .collect();
        let empty = rows.is_empty();
        // Follow the end once the new lines are laid out: a scroll asked
        // for when they arrive lands on the old end, one line short.
        let lines = div()
            .gap(4.)
            .when(empty, |s| {
                s.child(
                    text(t!("console.empty"))
                        .font_mono()
                        .text_size(12.)
                        .text_color(t.muted),
                )
            })
            .children(rows)
            .on_layout(cx.listener(|this, _, cx| {
                if this.follow {
                    cx.scroll_to("console-log", 0., f32::MAX, false);
                    // Windows measures the scroll view's content a moment
                    // later: once more then, or it stops above the end.
                    cx.spawn(async move |this, cx| {
                        cx.sleep(FOLLOW_AGAIN).await;
                        cx.update_entity(&this, |c, cx| {
                            if c.follow {
                                cx.scroll_to("console-log", 0., f32::MAX, false);
                            }
                        });
                    });
                }
            }));
        let log = scroll()
            .id("console-log")
            .flex_1()
            .min_h(px(120.))
            .px(12.)
            .py(4.)
            .child(lines);

        let shortcuts: Vec<Element> = SHORTCUTS
            .iter()
            .map(|(label, cmd)| {
                let cmd = cmd.to_string();
                ui::button(t!(*label))
                    .small()
                    .ghost()
                    .hint(t!("console.sends", cmd = cmd))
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
                    .child(
                        div()
                            .flex_row()
                            .flex_wrap()
                            .gap(4.)
                            .ml(-8.)
                            .children(shortcuts),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_row()
                            .items_center()
                            .gap(8.)
                            .child(
                                text_input()
                                    .text_size(14.)
                                    .w(px(200.))
                                    .value(self.filter.clone())
                                    .placeholder(t!("console.filter"))
                                    .leading_icon("magnifyingglass")
                                    .on_input(cx.listener(|this, e: &InputEvent, _| {
                                        this.filter = e.value.clone()
                                    })),
                            )
                            .child(
                                ui::switch(t!("console.auto_scroll"), self.follow).on_change(
                                    cx.listener(|this, e: &ChangeEvent, cx| {
                                        this.follow = e.checked();
                                        if this.follow {
                                            cx.scroll_to("console-log", 0., f32::MAX, false);
                                        }
                                    }),
                                ),
                            )
                            .child(
                                div().mr(-8.).child(
                                    ui::button(t!("console.clear"))
                                        .small()
                                        .ghost()
                                        .on_click(cx.listener(|this, _, _| this.lines.clear())),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex_col()
                    .rounded(12.)
                    .clip()
                    .py(8.)
                    .bg(t.surface)
                    .border(1.)
                    .border_color(t.border)
                    .child(log),
            )
            .child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(8.)
                    .child(
                        text_input()
                            .text_size(13.)
                            .py(6.)
                            .px(8.)
                            .border(1.)
                            .rounded(8.)
                            .border_color(crate::theme::field_border())
                            .flex_1()
                            .font_mono()
                            .value(self.draft.clone())
                            .placeholder(t!("console.command_placeholder"))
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
                    .child(
                        ui::button(t!("console.send")).on_click(cx.listener(|this, _, cx| {
                            let cmd = std::mem::take(&mut this.draft);
                            this.send(cmd, cx);
                        })),
                    ),
            )
    }
}
