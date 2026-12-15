//! Create a server: search the panel's ~300 games, pick one, name it.
//! AMP then downloads and installs the server ("Installing…" in the list).

use crate::state;
use amp_client::{AppSpec, PostCreate, Target};
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};
use rust_i18n::t;

/// Games most people look for first, shown before searching.
const POPULAR: [&str; 8] = [
    "Minecraft Java Edition",
    "Minecraft Bedrock",
    "Palworld",
    "Valheim",
    "Terraria",
    "Satisfactory",
    "Rust",
    "Project Zomboid",
];

pub struct Create {
    apps: Vec<AppSpec>,
    targets: Vec<Target>,
    loading: bool,
    error: Option<String>,
    query: String,
    selected: Option<AppSpec>,
    name: String,
    start_after: bool,
    creating: bool,
}

impl Create {
    pub fn new(cx: &mut Context<Self>) -> Self {
        if let Some(panel) = state::panel(cx) {
            state::run_bg(
                cx,
                move || Ok::<_, amp_client::Error>((panel.supported_apps()?, panel.targets()?)),
                |s, r, _| {
                    s.loading = false;
                    match r {
                        Ok((apps, targets)) => {
                            s.apps = apps;
                            s.targets = targets;
                        }
                        Err(e) => s.error = Some(state::describe(&e)),
                    }
                },
            );
        }
        Create {
            apps: Vec::new(),
            targets: Vec::new(),
            loading: true,
            error: None,
            query: String::new(),
            selected: None,
            name: String::new(),
            start_after: true,
            creating: false,
        }
    }

    fn matches(&self) -> Vec<&AppSpec> {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            let mut popular: Vec<&AppSpec> = POPULAR
                .iter()
                .filter_map(|name| {
                    self.apps
                        .iter()
                        .find(|a| a.label().eq_ignore_ascii_case(name))
                })
                .collect();
            if popular.is_empty() {
                popular = self.apps.iter().take(12).collect();
            }
            return popular;
        }
        self.apps
            .iter()
            .filter(|a| {
                a.label().to_lowercase().contains(&q) || a.description.to_lowercase().contains(&q)
            })
            .take(40)
            .collect()
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let (Some(app), Some(panel)) = (self.selected.clone(), state::panel(cx)) else {
            return;
        };
        let Some(target) = self
            .targets
            .iter()
            .find(|t| t.can_create)
            .or(self.targets.first())
            .cloned()
        else {
            self.error = Some(t!("new_server.no_target").into_owned());
            return;
        };
        let name = if self.name.trim().is_empty() {
            app.label().to_string()
        } else {
            self.name.trim().to_string()
        };
        let post = if self.start_after {
            PostCreate::UpdateAndStartOnce
        } else {
            PostCreate::UpdateOnce
        };
        self.creating = true;
        self.error = None;
        state::run_bg(
            cx,
            move || panel.create_instance(&app.id, &target.id, &name, post, true),
            |s, r, cx| {
                s.creating = false;
                match r {
                    Ok(()) => {
                        state::toast_ok(cx, t!("new_server.created"));
                        cx.navigate_root("/servers");
                    }
                    Err(e) => s.error = Some(state::describe(&e)),
                }
            },
        );
    }
}

impl Render for Create {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let mut body = scroll().p(24.).gap(18.).child(
            div()
                .gap(4.)
                .child(text(t!("new_server.title")).text_size(20.).semibold())
                .child(
                    text(t!("new_server.subtitle"))
                        .text_size(14.)
                        .text_color(t.muted),
                ),
        );
        if let Some(err) = &self.error {
            body = body.child(
                state::card(&t).child(text(err.clone()).text_size(14.).text_color(t.danger)),
            );
        }
        if self.loading {
            return screen(t!("new_server.title")).bg(t.background).child(
                body.child(
                    div()
                        .items_center()
                        .p(40.)
                        .child(ui::spinner().label(t!("new_server.loading"))),
                ),
            );
        }

        if let Some(app) = self.selected.clone() {
            let mut card = state::card(&t)
                .gap(14.)
                .max_w(px(560.))
                .child(
                    div()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .gap(2.)
                                .child(text(app.label().to_string()).text_size(17.).semibold())
                                .child(
                                    text(app.description.clone())
                                        .text_size(13.)
                                        .text_color(t.muted),
                                ),
                        )
                        .child(
                            ui::button(t!("new_server.change_game"))
                                .ghost()
                                .small()
                                .on_click(cx.listener(|this, _, _| this.selected = None)),
                        ),
                )
                .child(
                    ui::text_field(t!("new_server.name"), &self.name)
                        .placeholder(app.label().to_string())
                        .on_input(
                            cx.listener(|this, e: &InputEvent, _| this.name = e.value.clone()),
                        )
                        .on_submit(cx.listener(|this, _, cx| this.create(cx))),
                )
                .child(
                    ui::switch(t!("new_server.start_after"), self.start_after).on_change(
                        cx.listener(|this, e: &ChangeEvent, _| this.start_after = e.checked()),
                    ),
                )
                .child(
                    ui::button(if self.creating {
                        t!("new_server.creating")
                    } else {
                        t!("new_server.create")
                    })
                    .disabled(self.creating)
                    .on_click(cx.listener(|this, _, cx| this.create(cx))),
                );
            if !app.author.is_empty() {
                card = card.child(
                    text(t!("new_server.provided_by", author = app.author))
                        .text_size(11.)
                        .text_color(t.muted),
                );
            }
            return screen(t!("new_server.title"))
                .bg(t.background)
                .child(body.child(card));
        }

        let matches = self.matches();
        let last = matches.len().saturating_sub(1);
        let rows: Vec<Element> = matches
            .into_iter()
            .enumerate()
            .map(|(i, a)| {
                let pick = a.clone();
                div()
                    .flex_row()
                    .items_center()
                    .gap(12.)
                    .px(16.)
                    .py(10.)
                    .min_h(px(52.))
                    .when(i < last, |d| d.border_bottom(1., t.border))
                    .cursor(Cursor::Pointer)
                    .hover(move |s| s.bg(t.surface_alt))
                    .on_click(cx.listener(move |this, _, _| {
                        this.name = pick.label().to_string();
                        this.selected = Some(pick.clone());
                    }))
                    .child(
                        div()
                            .flex_1()
                            .gap(2.)
                            .child(text(a.label().to_string()).text_size(14.).medium())
                            .when(!a.description.trim().is_empty(), |d| {
                                d.child(
                                    text(a.description.clone())
                                        .text_size(12.)
                                        .text_color(t.muted)
                                        .truncate(),
                                )
                            }),
                    )
                    .child(
                        text(a.module.replace("Module", ""))
                            .text_size(12.)
                            .text_color(t.muted),
                    )
                    .into_element()
            })
            .collect();
        let count = rows.len();
        body = body
            .child(
                div().max_w(px(880.)).child(
                    text_input()
                        .text_size(14.)
                        .value(self.query.clone())
                        .placeholder(t!("new_server.search", n = self.apps.len()))
                        .leading_icon("magnifyingglass")
                        .autofocus()
                        .on_input(
                            cx.listener(|this, e: &InputEvent, _| this.query = e.value.clone()),
                        ),
                ),
            )
            .child(
                div()
                    .gap(8.)
                    .child(
                        text(if self.query.trim().is_empty() {
                            t!("new_server.popular")
                        } else if count == 1 {
                            t!("new_server.results_one", n = count)
                        } else {
                            t!("new_server.results_other", n = count)
                        })
                        .text_size(13.)
                        .text_color(t.muted),
                    )
                    .child(
                        state::card(&t)
                            .p(0.)
                            .gap(0.)
                            .clip()
                            .max_w(px(880.))
                            .children(rows),
                    ),
            );
        screen(t!("new_server.title")).bg(t.background).child(body)
    }
}
