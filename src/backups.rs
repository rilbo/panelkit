//! Backups kept by the panel: take one, restore one, delete one.

use crate::state;
use amp_client::{Backup, InstanceApi};
use prism::Alert;
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};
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
            "Sauvegarde PanelKit".to_string()
        } else {
            self.title.trim().to_string()
        };
        let api = self.api.clone();
        state::run_bg(
            cx,
            move || api.take_backup(&title, "Créée depuis PanelKit"),
            |s, r, cx| {
                s.busy = false;
                match r {
                    Ok(()) => {
                        s.title.clear();
                        state::toast_ok(
                            cx,
                            "Sauvegarde lancée. Elle apparaîtra ici une fois terminée.",
                        );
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
                format!("Restaurer « {} » ?", b.name),
                "Arrête le serveur avant. Les fichiers actuels seront remplacés par ceux de la sauvegarde.",
                "Restaurer",
            )
        } else {
            (
                format!("Supprimer « {} » ?", b.name),
                "La sauvegarde sera effacée du VPS.",
                "Supprimer",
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
                                                "Restauration lancée"
                                            } else {
                                                "Sauvegarde supprimée"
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
                .cancel("Annuler"),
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
                                        " · automatique"
                                    } else {
                                        ""
                                    }
                                ))
                                .text_size(12.)
                                .text_color(t.muted),
                            ),
                    )
                    .child(
                        ui::button("Restaurer")
                            .small()
                            .secondary()
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(move |this, _, cx| this.confirm(b1.clone(), true, cx)),
                            ),
                    )
                    .child(
                        ui::button("Supprimer")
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
                text("Aucune sauvegarde pour l'instant.")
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
                    .child(text("Nouvelle sauvegarde").text_size(14.).semibold())
                    .child(
                        div()
                            .flex_row()
                            .items_end()
                            .gap(8.)
                            .child(
                                div().flex_1().child(
                                    ui::text_field("Nom", &self.title)
                                        .placeholder("Avant la mise à jour des mods")
                                        .on_input(cx.listener(|this, e: &InputEvent, _| {
                                            this.title = e.value.clone()
                                        }))
                                        .on_submit(cx.listener(|this, _, cx| this.take(cx))),
                                ),
                            )
                            .child(
                                div().child(
                                    ui::button(if self.busy {
                                        "En cours…"
                                    } else {
                                        "Sauvegarder maintenant"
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
                        text(format!("{} sauvegarde(s) sur le VPS", self.list.len()))
                            .text_color(t.muted)
                            .text_size(13.),
                    )
                    .child(
                        ui::button("Actualiser")
                            .small()
                            .ghost()
                            .on_click(cx.listener(|this, _, cx| this.load(cx))),
                    ),
            )
            .child(scroll().id("backups-list").flex_1().child(list))
    }
}
