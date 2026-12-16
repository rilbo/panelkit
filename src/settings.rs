//! Settings: AMP's ~250 settings, by page (the game first) and group, with a
//! search. Changes are kept as a draft and saved together.

use crate::state;
use amp_client::{InstanceApi, Setting};
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};
use rust_i18n::t;
use std::collections::BTreeMap;

pub struct Settings {
    api: InstanceApi,
    all: Vec<Setting>,
    pages: Vec<String>,
    page: usize,
    query: String,
    /// node → new value, not saved yet.
    draft: BTreeMap<String, String>,
    loading: bool,
    saving: bool,
    error: Option<String>,
}

impl Settings {
    pub fn new(api: InstanceApi, cx: &mut Context<Self>) -> Self {
        let mut me = Settings {
            api,
            all: Vec::new(),
            pages: Vec::new(),
            page: 0,
            query: String::new(),
            draft: BTreeMap::new(),
            loading: true,
            saving: false,
            error: None,
        };
        me.load(cx);
        me
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        let api = self.api.clone();
        state::run_bg(
            cx,
            move || api.settings(),
            |s, r, _| {
                s.loading = false;
                match r {
                    Ok(mut all) => {
                        all.retain(|x| !x.is_structured());
                        all.sort_by(|a, b| a.group().cmp(&b.group()).then(a.order.cmp(&b.order)));
                        // The game's page first (the one named after the module), then the others.
                        let mut pages: Vec<String> = Vec::new();
                        for x in &all {
                            let p = x.section();
                            if !pages.contains(&p) {
                                pages.push(p);
                            }
                        }
                        let panel_pages = [
                            "Backups",
                            "Branding",
                            "External Services",
                            "File Manager",
                            "Security and Privacy",
                            "System Settings",
                        ];
                        pages.sort_by_key(|p| (panel_pages.contains(&p.as_str()), p.clone()));
                        s.pages = pages;
                        s.all = all;
                        s.error = None;
                    }
                    Err(e) => s.error = Some(state::describe(&e)),
                }
            },
        );
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.draft.is_empty() || self.saving {
            return;
        }
        self.saving = true;
        let changes: Vec<(String, String)> = self.draft.clone().into_iter().collect();
        let restart = changes
            .iter()
            .any(|(n, _)| self.all.iter().any(|s| &s.node == n && s.requires_restart));
        let api = self.api.clone();
        state::run_bg(
            cx,
            move || {
                let mut failed = Vec::new();
                for (node, value) in &changes {
                    if let Err(e) = api.set_config(node, value) {
                        failed.push(
                            t!(
                                "settings.failed_item",
                                node = node,
                                error = state::describe(&e)
                            )
                            .into_owned(),
                        );
                    }
                }
                failed
            },
            move |s, failed, cx| {
                s.saving = false;
                if failed.is_empty() {
                    s.draft.clear();
                    state::toast_ok(
                        cx,
                        if restart {
                            t!("settings.saved_restart")
                        } else {
                            t!("settings.saved")
                        },
                    );
                } else {
                    state::toast_error(cx, t!("settings.some_failed", list = failed.join("\n")));
                }
                s.load(cx);
            },
        );
    }

    fn value(&self, s: &Setting) -> String {
        self.draft
            .get(&s.node)
            .cloned()
            .unwrap_or_else(|| s.value_text())
    }

    fn set(&mut self, s: &Setting, value: String) {
        if value == s.value_text() {
            self.draft.remove(&s.node);
        } else {
            self.draft.insert(s.node.clone(), value);
        }
    }

    fn control(&self, s: &Setting, cx: &mut Context<Self>) -> Element {
        let t = Theme::of(cx);
        let value = self.value(s);
        let setting = s.clone();
        if s.read_only {
            return text(value)
                .text_color(t.muted)
                .font_mono()
                .text_size(13.)
                .into_element();
        }
        if s.is_bool() {
            let on = value.eq_ignore_ascii_case("true");
            return ui::switch("", on)
                .on_change(cx.listener(move |this, e: &ChangeEvent, _| {
                    this.set(
                        &setting,
                        if e.checked() {
                            "True".into()
                        } else {
                            "False".into()
                        },
                    )
                }))
                .into_element();
        }
        if s.is_enum() {
            let keys: Vec<String> = s.enum_values.keys().cloned().collect();
            let labels: Vec<String> = s.enum_values.values().cloned().collect();
            let selected = keys.iter().position(|k| *k == value);
            return picker(labels, selected)
                .text_size(14.)
                .w(px(240.))
                .placeholder(if value.is_empty() {
                    "—".to_string()
                } else {
                    value.clone()
                })
                .accessibility_label(s.name.clone())
                .on_change(cx.listener(move |this, e: &ChangeEvent, _| {
                    if let Some(k) = keys.get(e.index()) {
                        this.set(&setting, k.clone());
                    }
                }))
                .into_element();
        }
        let multiline = s.input_type.eq_ignore_ascii_case("textarea");
        if multiline {
            return text_area()
                .text_size(14.)
                .value(value)
                .max_h(px(140.))
                .w(px(320.))
                .on_input(
                    cx.listener(move |this, e: &InputEvent, _| this.set(&setting, e.value.clone())),
                )
                .into_element();
        }
        let mut input = text_input()
            .text_size(14.)
            .py(6.)
            .px(8.)
            .border(1.)
            .rounded(8.)
            .border_color(t.surface_alt)
            .bg(t.surface_alt)
            .flex_1()
            .value(value)
            .placeholder(s.placeholder.clone())
            .capitalize(Capitalize::None)
            .autocorrect(false)
            .secure(s.is_secret())
            .on_input(
                cx.listener(move |this, e: &InputEvent, _| this.set(&setting, e.value.clone())),
            )
            .on_submit(cx.listener(|this, _, cx| this.save(cx)));
        if s.input_type.eq_ignore_ascii_case("number") {
            input = input.keyboard(Keyboard::Decimal);
        }
        div()
            .flex_row()
            .items_center()
            .gap(6.)
            .w(px(240.))
            .child(input)
            .when(!s.suffix.is_empty(), |d| {
                d.child(text(s.suffix.clone()).text_size(12.).text_color(t.muted))
            })
            .into_element()
    }
}

impl Render for Settings {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        if self.loading && self.all.is_empty() {
            return div()
                .items_center()
                .p(30.)
                .child(ui::spinner().label(t!("settings.loading")));
        }
        if let Some(e) = &self.error {
            return div()
                .p(16.)
                .child(text(e.clone()).text_size(14.).text_color(t.danger));
        }
        let q = self.query.trim().to_lowercase();
        let page = self.pages.get(self.page).cloned().unwrap_or_default();
        let shown: Vec<&Setting> = self
            .all
            .iter()
            .filter(|s| {
                if q.is_empty() {
                    s.section() == page
                } else {
                    s.name.to_lowercase().contains(&q) || s.description.to_lowercase().contains(&q)
                }
            })
            .collect();

        // Group → rows.
        let mut groups: Vec<(String, Vec<&Setting>)> = Vec::new();
        for s in shown {
            let g = if q.is_empty() {
                s.group()
            } else {
                format!("{} › {}", s.section(), s.group())
            };
            match groups.iter_mut().find(|(name, _)| *name == g) {
                Some((_, list)) => list.push(s),
                None => groups.push((g, vec![s])),
            }
        }
        let cards: Vec<Element> = groups
            .iter()
            .map(|(name, list)| {
                let rows: Vec<Element> = list
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let changed = self.draft.contains_key(&s.node);
                        div()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(12.)
                            .py(8.)
                            .when(i > 0, |d| d.border_top(1., t.border))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(220.))
                                    .gap(2.)
                                    .child(
                                        div()
                                            .flex_row()
                                            .items_center()
                                            .gap(6.)
                                            .child(text(s.name.clone()).text_size(14.))
                                            .when(changed, |d| {
                                                d.child(
                                                    text(t!("settings.modified"))
                                                        .text_size(11.)
                                                        .text_color(t.accent),
                                                )
                                            })
                                            .when(s.requires_restart, |d| {
                                                d.child(
                                                    text(t!("settings.needs_restart"))
                                                        .text_size(11.)
                                                        .text_color(t.muted),
                                                )
                                            }),
                                    )
                                    .when(!s.description.is_empty(), |d| {
                                        d.child(
                                            text(s.description.clone())
                                                .text_size(13.)
                                                .text_color(t.muted),
                                        )
                                    }),
                            )
                            .child(self.control(s, cx))
                            .into_element()
                    })
                    .collect();
                state::card(&t)
                    .gap(0.)
                    .child(
                        text(if name.is_empty() {
                            t!("settings.general").into_owned()
                        } else {
                            name.clone()
                        })
                        .semibold()
                        .text_size(14.)
                        .pb(8.),
                    )
                    .children(rows)
                    .into_element()
            })
            .collect();

        let pages_picker = picker(self.pages.clone(), Some(self.page))
            .text_size(14.)
            .accessibility_label(t!("settings.page_picker"))
            .on_change(cx.listener(|this, e: &ChangeEvent, _| this.page = e.index()));
        let n = self.draft.len();
        div()
            .flex_1()
            .gap(10.)
            .max_w(px(880.))
            .child(
                div()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(8.)
                    .child(pages_picker)
                    .child(
                        text_input()
                            .text_size(14.)
                            .w(px(240.))
                            .value(self.query.clone())
                            .placeholder(t!("settings.search"))
                            .leading_icon("magnifyingglass")
                            .on_input(
                                cx.listener(|this, e: &InputEvent, _| this.query = e.value.clone()),
                            ),
                    )
                    .child(div().flex_1())
                    .when(n > 0, |d| {
                        d.child(
                            ui::button(t!("common.cancel"))
                                .secondary()
                                .on_click(cx.listener(|this, _, _| this.draft.clear())),
                        )
                    })
                    .child(
                        ui::button(if self.saving {
                            t!("settings.saving")
                        } else if n > 0 {
                            t!("settings.save_count", n = n)
                        } else {
                            t!("settings.save")
                        })
                        .when(n == 0, |b| b.secondary())
                        .disabled(n == 0 || self.saving)
                        .on_click(cx.listener(|this, _, cx| this.save(cx))),
                    ),
            )
            .child(
                scroll()
                    .id("settings-list")
                    .flex_1()
                    .min_h(px(240.))
                    .gap(12.)
                    .when(cards.is_empty(), |s| {
                        s.child(
                            text(t!("settings.no_match"))
                                .text_size(14.)
                                .text_color(t.muted)
                                .p(12.),
                        )
                    })
                    .children(cards),
            )
    }
}
