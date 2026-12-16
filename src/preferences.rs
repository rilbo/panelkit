//! Preferences: the theme and the language (saved, applied at once), the
//! signed-in account, and the app's version.

use crate::login;
use crate::state;
use crate::theme;
use prism::prelude::*;
use prism::ui::{self, Theme};
use prism::{Div, Element, Locale};
use rust_i18n::t;
use std::rc::Rc;

/// Storage keys (plain storage: not secrets).
const KEY_THEME: &str = "pref.theme";
const KEY_LANG: &str = "pref.lang";

/// The theme choices, as saved.
const THEMES: [&str; 3] = ["system", "light", "dark"];
/// The language choices, as saved: the system's, then each locale file.
const LANGS: [&str; 3] = ["system", "en", "fr"];

const REPO: &str = "https://github.com/rilbo/panelkit";

/// Applies the saved theme and language (at launch).
pub fn apply_saved(cx: &mut App) {
    let theme = cx.storage().get(KEY_THEME).unwrap_or_default();
    let lang = cx.storage().get(KEY_LANG).unwrap_or_default();
    ui::set_theme(cx, theme::for_choice(&theme));
    set_language(cx, &lang);
}

/// Uses `choice` (`system`, `en`, `fr`…) for the app's texts and Prism's own
/// (the "‹ Back" button). PANELKIT_LANG, when set, wins.
fn set_language(cx: &mut App, choice: &str) {
    let lang = crate::resolve_locale(choice);
    rust_i18n::set_locale(&lang);
    cx.set_locale(Some(Locale::new(&lang)));
}

pub struct Preferences;

impl Preferences {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Preferences
    }

    fn pick_theme(&mut self, i: usize, cx: &mut Context<Self>) {
        let choice = THEMES[i];
        cx.storage().set(KEY_THEME, choice);
        ui::set_theme(cx, theme::for_choice(choice));
    }

    fn pick_lang(&mut self, i: usize, cx: &mut Context<Self>) {
        let choice = LANGS[i];
        cx.storage().set(KEY_LANG, choice);
        set_language(cx, choice);
    }
}

impl Render for Preferences {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let theme_now = cx.storage().get(KEY_THEME).unwrap_or_default();
        let lang_now = cx.storage().get(KEY_LANG).unwrap_or_default();
        let theme_i = THEMES.iter().position(|c| *c == theme_now).unwrap_or(0);
        let lang_i = LANGS.iter().position(|c| *c == lang_now).unwrap_or(0);

        let theme_labels = [
            t!("prefs.system"),
            t!("prefs.theme_light"),
            t!("prefs.theme_dark"),
        ];
        // Language names stay in their own language.
        let lang_labels = [t!("prefs.system"), "English".into(), "Français".into()];

        let appearance = section(
            &t,
            &t!("prefs.general"),
            vec![
                row(
                    &t,
                    &t!("prefs.theme"),
                    choice(
                        cx,
                        &t!("prefs.theme"),
                        &theme_labels,
                        theme_i,
                        |this, i, cx| this.pick_theme(i, cx),
                    ),
                ),
                row(
                    &t,
                    &t!("prefs.language"),
                    choice(
                        cx,
                        &t!("prefs.language"),
                        &lang_labels,
                        lang_i,
                        |this, i, cx| this.pick_lang(i, cx),
                    ),
                ),
            ],
        );

        let account = match state::panel(cx) {
            Some(p) => {
                let count = cx
                    .try_global::<state::Conn>()
                    .map(|c| c.instances.len())
                    .unwrap_or(0);
                let remembered = if p.remember_token().is_empty() {
                    t!("prefs.off")
                } else {
                    t!("prefs.on")
                };
                section(
                    &t,
                    &t!("prefs.account"),
                    vec![
                        row(
                            &t,
                            &t!("prefs.panel"),
                            value(&t, &p.origin().replace("https://", "")),
                        ),
                        row(&t, &t!("prefs.user"), value(&t, &p.username())),
                        row(&t, &t!("prefs.remembered"), value(&t, &remembered)),
                        row(&t, &t!("prefs.instances"), value(&t, &count.to_string())),
                        row(
                            &t,
                            "",
                            ui::button(t!("servers.sign_out"))
                                .secondary()
                                .small()
                                .on_click(Rc::new(|_: &ClickEvent, app: &mut App| {
                                    login::sign_out(app)
                                })),
                        ),
                    ],
                )
            }
            None => section(
                &t,
                &t!("prefs.account"),
                vec![
                    text(t!("prefs.signed_out"))
                        .text_size(14.)
                        .text_color(t.muted)
                        .into_element(),
                ],
            ),
        };

        let about =
            section(
                &t,
                &t!("prefs.about"),
                vec![
                    row(
                        &t,
                        &t!("prefs.version"),
                        value(&t, env!("CARGO_PKG_VERSION")),
                    ),
                    row(
                        &t,
                        &t!("prefs.license"),
                        value(&t, &t!("prefs.license_value")),
                    ),
                    row(
                        &t,
                        "",
                        div()
                            .flex_row()
                            .gap(8.)
                            .child(ui::button(t!("prefs.source")).secondary().small().on_click(
                                Rc::new(|_: &ClickEvent, app: &mut App| app.open_url(REPO)),
                            ))
                            .child(ui::button(t!("prefs.report")).secondary().small().on_click(
                                Rc::new(|_: &ClickEvent, app: &mut App| {
                                    app.open_url(format!("{REPO}/issues/new/choose"))
                                }),
                            )),
                    ),
                    text(t!("login.footer"))
                        .text_size(12.)
                        .text_color(t.muted)
                        .into_element(),
                ],
            );

        screen(t!("prefs.title")).bg(t.background).child(
            scroll().child(
                div().w_full().items_center().p(24.).child(
                    div()
                        .w_full()
                        .max_w(px(640.))
                        .gap(24.)
                        .child(appearance)
                        .child(account)
                        .child(about),
                ),
            ),
        )
    }
}

/// A titled group of rows.
fn section(t: &Theme, title: &str, rows: Vec<Element>) -> Div {
    div()
        .gap(8.)
        .child(
            text(title.to_string())
                .text_size(13.)
                .semibold()
                .text_color(t.muted),
        )
        .child(state::card(t).gap(14.).children(rows))
}

/// A label on the left, its control or value on the right.
fn row(t: &Theme, label: &str, control: impl IntoElement) -> Element {
    div()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(12.)
        .min_h(px(28.))
        .child(text(label.to_string()).text_size(14.).text_color(t.text))
        .child(control)
        .into_element()
}

fn value(t: &Theme, v: &str) -> Div {
    div().child(text(v.to_string()).text_size(14.).text_color(t.muted))
}

/// A small segmented picker: one option is on.
fn choice<T: 'static>(
    cx: &Context<T>,
    name: &str,
    labels: &[std::borrow::Cow<'_, str>],
    selected: usize,
    on_pick: impl Fn(&mut T, usize, &mut Context<T>) + Clone + 'static,
) -> Div {
    let t = Theme::of(cx);
    let mut group = div()
        .flex_row()
        .gap(2.)
        .p(2.)
        .rounded(8.)
        .bg(t.surface_alt)
        .accessibility_role(Role::RadioGroup);
    for (i, label) in labels.iter().enumerate() {
        let on = i == selected;
        let pick = on_pick.clone();
        group = group.child(
            div()
                .px(12.)
                .py(4.)
                .rounded(6.)
                .cursor(Cursor::Pointer)
                .border(1.)
                .border_color(if on { t.border } else { Color::TRANSPARENT })
                .when(on, |d| d.bg(t.surface))
                .accessibility_role(Role::Radio)
                // "Theme: System", not just "System": both pickers have one.
                .accessibility_label(format!("{name}: {label}"))
                .accessibility_selected(on)
                .on_click(cx.listener(move |this, _, cx| pick(this, i, cx)))
                .child(
                    text(label.to_string())
                        .text_size(13.)
                        .medium()
                        .text_color(if on { t.text } else { t.muted })
                        .accessibility_hidden(),
                ),
        );
    }
    group
}
