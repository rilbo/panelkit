//! PanelKit's look: neutral grays, one violet accent, 14 pt text, and a
//! calmer button (medium weight, outlined secondary, gray ghost).

use prism::prelude::*;
use prism::ui::{self, Size, Theme, Variant};
use prism::{Div, Element};

/// The accent: primary buttons, switches, focus. White text reads on it.
pub fn accent() -> Color {
    rgb(0x6E56CF)
}

fn light() -> Theme {
    let mut t = Theme::light();
    t.accent = accent();
    t.on_accent = rgb(0xFFFFFF);
    t.background = rgb(0xF7F7F8);
    t.surface = rgb(0xFFFFFF);
    t.surface_alt = rgb(0xF1F1F3);
    t.text = rgb(0x18181B);
    t.muted = rgb(0x6B6B76);
    t.border = rgb(0xE6E6E9);
    t.success = rgb(0x1E9E5A);
    tune(t)
}

fn dark() -> Theme {
    let mut t = Theme::dark();
    t.accent = accent();
    t.on_accent = rgb(0xFFFFFF);
    t.background = rgb(0x111113);
    t.surface = rgb(0x18181B);
    t.surface_alt = rgb(0x222226);
    t.text = rgb(0xEDEDEF);
    t.muted = rgb(0x8E8E99);
    t.border = rgb(0x2A2A30);
    t.success = rgb(0x3DD68C);
    tune(t)
}

fn system() -> Theme {
    let (l, d) = (light(), dark());
    let mut t = Theme::system();
    t.accent = adaptive(l.accent, d.accent);
    t.on_accent = adaptive(l.on_accent, d.on_accent);
    t.background = adaptive(l.background, d.background);
    t.surface = adaptive(l.surface, d.surface);
    t.surface_alt = adaptive(l.surface_alt, d.surface_alt);
    t.text = adaptive(l.text, d.text);
    t.muted = adaptive(l.muted, d.muted);
    t.border = adaptive(l.border, d.border);
    t.danger = adaptive(l.danger, d.danger);
    t.success = adaptive(l.success, d.success);
    tune(t)
}

fn tune(mut t: Theme) -> Theme {
    t.radius = 8.;
    t.font_size = 14.;
    t.override_component(button)
        .override_component(switch)
        .override_component(text_field)
}

/// The theme for a saved choice: `light`, `dark`, else the system's.
pub fn for_choice(choice: &str) -> Theme {
    #[cfg(debug_assertions)]
    if std::env::var("PANELKIT_DEV_THEME").is_ok() {
        return theme();
    }
    match choice {
        "light" => light(),
        "dark" => dark(),
        _ => system(),
    }
}

/// The app's theme at launch: the system's light or dark.
pub fn theme() -> Theme {
    // Development only: PANELKIT_DEV_THEME=light|dark forces one (screenshots).
    #[cfg(debug_assertions)]
    match std::env::var("PANELKIT_DEV_THEME").as_deref() {
        Ok("light") => return light(),
        Ok("dark") => return dark(),
        _ => {}
    }
    system()
}

/// Outline of text inputs: visible on white and on the dark surface.
pub fn field_border() -> Color {
    adaptive(rgb(0xC4C4CC), rgb(0x4A4A53))
}

/// Amber for "getting high" (gauges, starting/stopping dots).
pub fn warning() -> Color {
    adaptive(rgb(0xD97706), rgb(0xF5A524))
}

/// `ui::button`, drawn calmer than Prism's default.
fn button(b: ui::Button, cx: &mut App) -> Element {
    let t = Theme::of(cx);
    let (bg, fg, border) = match b.variant {
        Variant::Primary => (Some(t.accent), t.on_accent, None),
        Variant::Secondary => (Some(t.surface), t.text, Some(t.border)),
        Variant::Ghost => (None, t.muted, None),
        Variant::Danger => (Some(t.danger), rgb(0xFFFFFF), None),
    };
    let ghost = matches!(b.variant, Variant::Ghost);
    let (px_, py_, font) = match b.size {
        Size::Small => (if ghost { 8. } else { 10. }, 4., t.font_size - 1.),
        Size::Medium => (if ghost { 8. } else { 14. }, 7., t.font_size),
        Size::Large => (if ghost { 8. } else { 18. }, 10., t.font_size + 1.),
    };
    let hover_bg = t.surface_alt;
    let mut el = div()
        .flex_row()
        .items_center()
        .justify_center()
        .px(px_)
        .py(py_)
        .rounded(t.radius)
        .accessibility_role(if b.link.is_some() {
            Role::Link
        } else {
            Role::Button
        })
        .accessibility_label(b.label.clone())
        .accessibility_disabled(b.disabled)
        .when_some(b.hint, |d, h| d.accessibility_hint(h))
        .when_some(bg, |d, c| d.bg(c))
        // Every variant gets the 1 pt border (clear when unused), so a filled
        // and an outlined button side by side have the same height.
        .border(1.)
        .border_color(border.unwrap_or(Color::TRANSPARENT))
        .when(b.disabled, |d| d.opacity(0.45))
        .when(!b.full_width, |d| d.self_start())
        .child(
            text(b.label)
                .text_color(fg)
                .text_size(font)
                .medium()
                .accessibility_hidden(),
        );
    let link = b.link.filter(|_| !b.disabled);
    let copy = b.copy_on_click.filter(|_| !b.disabled);
    let active = link.is_some() || copy.is_some() || (b.on_click.is_some() && !b.disabled);
    if let Some(path) = link {
        el = el.link(path);
    }
    if let Some(text) = copy {
        el = el.copy_on_click(text);
    }
    if let Some(h) = b.on_copied {
        el = el.on_copied(h);
    }
    if let (Some(h), false) = (b.on_click, b.disabled) {
        el = el.on_click(h);
    }
    if active {
        el = el.cursor(Cursor::Pointer);
        el = if ghost {
            el.hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(hover_bg).opacity(0.8))
        } else {
            el.hover(|s| s.opacity(0.88)).active(|s| s.opacity(0.75))
        };
    }
    el.into_element()
}

/// A div that looks like a secondary `ui::button`, for menus (`on_click_menu`).
pub fn menu_button(cx: &App, label: &str, ghost: bool) -> Div {
    let t = Theme::of(cx);
    let hover = t.surface_alt;
    div()
        .flex_row()
        .items_center()
        .justify_center()
        .px(if ghost { 8. } else { 14. })
        .py(if ghost { 4. } else { 7. })
        .rounded(t.radius)
        .cursor(Cursor::Pointer)
        .border(1.)
        .border_color(if ghost { Color::TRANSPARENT } else { t.border })
        .when(!ghost, |d| d.bg(t.surface))
        .hover(move |s| s.bg(hover))
        .accessibility_role(Role::Button)
        .accessibility_label(label.to_string())
        .child(
            text(label.to_string())
                .text_size(t.font_size)
                .medium()
                .text_color(if ghost { t.muted } else { t.text })
                .accessibility_hidden(),
        )
}

/// A square ghost button showing only a symbol (refresh, settings). `label`
/// is what screen readers say.
pub fn icon_button(cx: &App, symbol: &str, label: &str) -> Div {
    let t = Theme::of(cx);
    let hover = t.surface_alt;
    div()
        .size(px(32.))
        .items_center()
        .justify_center()
        .rounded(t.radius)
        .cursor(Cursor::Pointer)
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(hover).opacity(0.8))
        .accessibility_role(Role::Button)
        .accessibility_label(label.to_string())
        .child(image(symbol.to_string()).text_size(16.).text_color(t.muted))
}

/// `ui::switch`: 14 pt label and a smaller, macOS-sized track.
fn switch(sw: ui::Switch, cx: &mut App) -> Element {
    let t = Theme::of(cx);
    let track = div()
        .w(px(32.))
        .h(px(18.))
        .p(2.)
        .rounded(9.)
        .flex_row()
        .bg(if sw.on {
            t.accent
        } else {
            adaptive(rgb(0xC4C4CC), rgb(0x4A4A53))
        })
        .when(sw.on, |d| d.justify_end())
        .accessibility_hidden()
        .child(div().size(px(14.)).rounded(7.).bg(rgb(0xFFFFFF)));
    let mut el = div()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(10.)
        .cursor(Cursor::Pointer)
        .child(
            text(sw.label.clone())
                .text_size(t.font_size - 1.)
                .text_color(t.muted)
                .flex_1()
                .accessibility_hidden(),
        )
        .child(track)
        .accessibility_role(Role::Switch)
        .accessibility_label(sw.label.clone())
        .accessibility_checked(sw.on)
        .accessibility_disabled(sw.disabled)
        .when(sw.disabled, |d| d.opacity(0.45));
    if let (Some(h), false) = (sw.on_change, sw.disabled) {
        let next = if sw.on { 0. } else { 1. };
        el = el.on_click(std::rc::Rc::new(move |_: &ClickEvent, app: &mut App| {
            h(&ChangeEvent { value: next }, app)
        }));
    }
    el.into_element()
}

/// `ui::text_field`: 14 pt input, 13 pt label.
fn text_field(f: ui::TextField, cx: &mut App) -> Element {
    let t = Theme::of(cx);
    let note = f.error.clone().or(f.helper.clone());
    let c = f.config;
    let mut input = text_input()
        .text_size(t.font_size)
        .value(f.value)
        .placeholder(f.placeholder)
        .accessibility_label(f.label.clone())
        .when_some(note.clone(), |i, n| i.accessibility_hint(n))
        // The 6 × 8 pt inset macOS and the web give a styled field by
        // default, set explicitly: Windows gives it none.
        .py(6.)
        .px(8.)
        .border(1.)
        .rounded(8.)
        .border_color(if f.error.is_some() {
            t.danger
        } else {
            field_border()
        })
        .secure(c.secure)
        .keyboard(c.keyboard)
        .return_key(c.return_key)
        .capitalize(c.capitalize)
        .autocorrect(c.autocorrect);
    if let Some(h) = f.on_submit {
        input = input.on_submit(h);
    }
    if let Some(h) = f.on_input {
        input = input.on_input(h);
    }
    div()
        .gap(6.)
        .child(
            text(f.label)
                .text_size(t.font_size - 1.)
                .text_color(t.text)
                .accessibility_hidden(),
        )
        .child(input)
        .when_some(note, |d, n| {
            d.child(
                text(n)
                    .text_size(t.font_size - 2.)
                    .text_color(if f.error.is_some() { t.danger } else { t.muted })
                    .accessibility_hidden(),
            )
        })
        .into_element()
}
