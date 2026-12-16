//! Backups kept by the panel: take one, restore one, delete one.

use crate::state;
use amp_client::{Backup, InstanceApi};
use prism::Alert;
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};
use rust_i18n::t;
use std::rc::Rc;

pub struct Backups {
    api: InstanceApi,
    list: Vec<Backup>,
    loading: bool,
    busy: bool,
    error: Option<String>,
    title: String,
}

impl Backups {
    pub fn new(api: InstanceApi, cx: &mut Context<Self>) -> Self {
        let mut me = Backups {
            api,
            list: Vec::new(),
            loading: true,
            busy: false,
            error: None,
            title: String::new(),
        };
        me.load(cx);
        me
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        let api = self.api.clone();
        state::run_bg(
            cx,
            move || api.backups(),
            |s, r, _| {
                s.loading = false;
                match r {
                    Ok(list) => {
                        s.list = list;
                        s.error = None;
                    }
                    Err(e) => s.error = Some(state::describe(&e)),
                }
            },
        );
    }

    fn take(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let title = if self.title.trim().is_empty() {
            t!("backups.default_title").into_owned()
        } else {
            self.title.trim().to_string()
        };
        let description = t!("backups.default_description").into_owned();
        let api = self.api.clone();
        state::run_bg(
            cx,
            move || api.take_backup(&title, &description),
            |s, r, cx| {
                s.busy = false;
                match r {
                    Ok(()) => {
                        s.title.clear();
                        state::toast_ok(cx, t!("backups.started"));
                    }
                    Err(e) => state::toast_error(cx, state::describe(&e)),
                }
                s.load(cx);
            },
        );
    }

    fn confirm(&mut self, b: Backup, restore: bool, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let (title, message, button) = if restore {
            (
                t!("backups.restore_title", name = b.name),
                t!("backups.restore_message"),
                t!("backups.restore"),
            )
        } else {
            (
                t!("common.delete_named", name = b.name),
                t!("backups.delete_message"),
                t!("common.delete"),
            )
        };
        cx.show_alert(
            Alert::new(title)
                .message(message)
                .destructive(
                    button,
                    Rc::new(move |_: &ClickEvent, app: &mut App| {
                        let id = b.id.clone();
                        entity.update(app, |s, cx| {
                            let api = s.api.clone();
                            s.busy = true;
                            state::run_bg(
                                cx,
                                move || {
                                    if restore {
                                        api.restore_backup(&id)
                                    } else {
                                        api.delete_backup(&id)
                                    }
                                },
                                move |s, r, cx| {
                                    s.busy = false;
                                    match r {
                                        Ok(()) => state::toast_ok(
                                            cx,
                                            if restore {
                                                t!("backups.restore_started")
                                            } else {
                                                t!("backups.deleted")
                                            },
                                        ),
                                        Err(e) => state::toast_error(cx, state::describe(&e)),
                                    }
                                    s.load(cx);
                                },
                            );
                        });
                    }),
                )
                .cancel(t!("common.cancel")),
        );
    }
}

impl Render for Backups {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let rows: Vec<Element> = self
            .list
            .iter()
            .map(|b| {
                let (b1, b2) = (b.clone(), b.clone());
                div()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(12.)
                    .py(10.)
                    .border_bottom(1., t.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(220.))
                            .gap(2.)
                            .child(text(b.name.clone()).text_size(14.).medium())
                            .child(
                                text(format!(
                                    "{} · {}{}",
                                    state::when(cx, b.modified_date),
                                    state::bytes(b.total_size_bytes),
                                    if b.created_automatically {
                                        format!(" · {}", t!("backups.automatic"))
                                    } else {
                                        String::new()
                                    }
                                ))
                                .text_size(12.)
                                .text_color(t.muted),
                            ),
                    )
                    .child(
                        ui::button(t!("backups.restore"))
                            .small()
                            .secondary()
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(move |this, _, cx| this.confirm(b1.clone(), true, cx)),
                            ),
                    )
                    .child(
                        ui::button(t!("common.delete"))
                            .small()
                            .ghost()
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(move |this, _, cx| this.confirm(b2.clone(), false, cx)),
                            ),
                    )
                    .into_element()
            })
            .collect();
        let mut list = if !self.loading && self.error.is_none() && self.list.is_empty() {
            div()
        } else {
            state::card(&t).gap(0.)
        };
        if let Some(e) = &self.error {
            list = list.child(text(e.clone()).text_size(14.).text_color(t.danger));
        } else if self.loading && self.list.is_empty() {
            list = list.child(div().items_center().p(20.).child(ui::spinner()));
        } else if self.list.is_empty() {
            list = list.child(
                text(t!("backups.empty"))
                    .text_size(13.)
                    .text_color(t.muted)
                    .py(8.),
            );
        } else {
            list = list.children(rows);
        }
        div()
            .flex_1()
            .gap(12.)
            .max_w(px(880.))
            .child(
                state::card(&t)
                    .gap(10.)
                    .child(text(t!("backups.new")).text_size(14.).semibold())
                    .child(
                        div()
                            .flex_row()
                            .items_end()
                            .gap(8.)
                            .child(
                                div().flex_1().child(
                                    ui::text_field(t!("backups.name"), &self.title)
                                        .placeholder(t!("backups.name_placeholder"))
                                        .on_input(cx.listener(|this, e: &InputEvent, _| {
                                            this.title = e.value.clone()
                                        }))
                                        .on_submit(cx.listener(|this, _, cx| this.take(cx))),
                                ),
                            )
                            .child(
                                div().child(
                                    ui::button(if self.busy {
                                        t!("backups.working")
                                    } else {
                                        t!("backups.backup_now")
                                    })
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|this, _, cx| this.take(cx))),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mr(-8.)
                    .child(
                        text(match self.list.len() {
                            1 => t!("backups.count_one", n = 1),
                            n => t!("backups.count_other", n = n),
                        })
                        .text_color(t.muted)
                        .text_size(13.),
                    )
                    .child(
                        ui::button(t!("common.refresh"))
                            .small()
                            .ghost()
                            .on_click(cx.listener(|this, _, cx| this.load(cx))),
                    ),
            )
            .child(scroll().id("backups-list").flex_1().child(list))
    }
}
