//! Sign-in: the panel address, username and password (and the 2FA code
//! when AMP asks). "Stay signed in" keeps AMP's remember token in the
//! system's secure storage (Keychain, Credential Manager): never the password.

use crate::state::{self, Conn, KEY_TOKEN, KEY_URL, KEY_USER};
use amp_client::{LoginOutcome, Panel};
use prism::prelude::*;
use prism::ui::{self, Theme};
use rust_i18n::t;

pub struct Login {
    url: String,
    user: String,
    password: String,
    code: String,
    remember: bool,
    needs_code: bool,
    busy: bool,
    /// Signing in again with a saved token, at launch.
    resuming: bool,
    error: Option<String>,
}

impl Login {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let url = cx.storage().get(KEY_URL).unwrap_or_default();
        let user = cx.storage().get(KEY_USER).unwrap_or_else(|| "admin".into());
        let me = Login {
            url: url.clone(),
            user: user.clone(),
            password: String::new(),
            code: String::new(),
            remember: true,
            needs_code: false,
            busy: false,
            resuming: !url.is_empty(),
            error: None,
        };
        // Development only: sign in from the environment, to try screens quickly.
        // PANELKIT_DEV_URL, PANELKIT_DEV_USER, PANELKIT_DEV_PASSWORD_FILE (the
        // password stays in a file, never in the code or the shell history).
        #[cfg(debug_assertions)]
        if let (Ok(u), Ok(f)) = (
            std::env::var("PANELKIT_DEV_URL"),
            std::env::var("PANELKIT_DEV_PASSWORD_FILE"),
        ) && let Ok(pw) = std::fs::read_to_string(f)
        {
            let mut me = me;
            me.url = u;
            me.user = std::env::var("PANELKIT_DEV_USER").unwrap_or_else(|_| "admin".into());
            me.password = pw.trim_end_matches(['\n', '\r']).to_string();
            me.remember = false;
            me.resuming = false;
            me.submit(cx);
            return me;
        }
        if !url.is_empty() {
            cx.spawn(async move |this, cx| {
                let token = cx.secure_storage().get(KEY_TOKEN).await.ok().flatten();
                let Some(token) = token.filter(|t| !t.is_empty()) else {
                    cx.update_entity(&this, |l, _| l.resuming = false);
                    return;
                };
                let outcome = cx
                    .background(move || Panel::resume(&url, &user, &token))
                    .await;
                match outcome {
                    Ok(LoginOutcome::LoggedIn(panel)) => {
                        let token = panel.remember_token();
                        if !token.is_empty() {
                            let _ = cx.secure_storage().set(KEY_TOKEN, &token).await;
                        }
                        cx.update(|app| enter(app, panel));
                    }
                    // The panel refused the token: forget it.
                    Ok(_) => {
                        let _ = cx.secure_storage().delete(KEY_TOKEN).await;
                        cx.update_entity(&this, |l, _| l.resuming = false);
                    }
                    // Offline or panel down: keep the token, say why.
                    Err(e) => {
                        cx.update_entity(&this, |l, _| {
                            l.resuming = false;
                            l.error = Some(state::describe(&e));
                        });
                    }
                }
            });
        }
        me
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.url.trim().is_empty() || self.user.trim().is_empty() || self.password.is_empty() {
            self.error = Some(t!("login.missing_fields").into_owned());
            return;
        }
        if let Err(e) = amp_client::normalize_url(&self.url) {
            self.error = Some(state::describe(&e));
            return;
        }
        self.busy = true;
        self.error = None;
        let (url, user, pw, code, remember) = (
            self.url.trim().to_string(),
            self.user.trim().to_string(),
            self.password.clone(),
            self.code.trim().to_string(),
            self.remember,
        );
        cx.spawn(async move |this, cx| {
            let (u, us) = (url.clone(), user.clone());
            let outcome = cx
                .background(move || Panel::login(&u, &us, &pw, &code, remember))
                .await;
            match outcome {
                Ok(LoginOutcome::LoggedIn(panel)) => {
                    cx.update(|app| {
                        app.storage().set(KEY_URL, &url);
                        app.storage().set(KEY_USER, &user);
                    });
                    let token = panel.remember_token();
                    if remember && !token.is_empty() {
                        let _ = cx.secure_storage().set(KEY_TOKEN, &token).await;
                    } else {
                        let _ = cx.secure_storage().delete(KEY_TOKEN).await;
                    }
                    cx.update_entity(&this, |l, _| {
                        l.busy = false;
                        l.password.clear();
                        l.code.clear();
                        l.needs_code = false;
                    });
                    cx.update(|app| enter(app, panel));
                }
                Ok(LoginOutcome::TwoFactorRequired) => {
                    cx.update_entity(&this, |l, _| {
                        l.busy = false;
                        l.error = if l.needs_code {
                            Some(t!("login.wrong_code").into_owned())
                        } else {
                            None
                        };
                        l.needs_code = true;
                    });
                }
                Ok(LoginOutcome::PasswordChangeRequired) => {
                    cx.update_entity(&this, |l, _| {
                        l.busy = false;
                        l.error = Some(t!("login.password_change").into_owned());
                    });
                }
                Ok(LoginOutcome::Failed(reason)) => {
                    cx.update_entity(&this, |l, _| {
                        l.busy = false;
                        l.error = Some(t!("login.refused", reason = reason).into_owned());
                    });
                }
                Err(e) => {
                    cx.update_entity(&this, |l, _| {
                        l.busy = false;
                        l.error = Some(state::describe(&e));
                    });
                }
            }
        });
    }
}

/// Keeps the panel and opens the server list.
pub fn enter(app: &mut App, panel: Panel) {
    app.update_global(|c: &mut Conn| {
        c.panel = Some(panel);
        c.instances.clear();
    });
    app.navigate_root("/servers");
    // Development only: open another screen right away (PANELKIT_DEV_OPEN=/servers/<id>).
    #[cfg(debug_assertions)]
    if let Ok(path) = std::env::var("PANELKIT_DEV_OPEN") {
        app.navigate(path);
    }
}

/// Forgets the session (and the saved token) and goes back to sign-in.
pub fn sign_out(app: &mut App) {
    let panel = app.update_global(|c: &mut Conn| {
        c.instances.clear();
        c.panel.take()
    });
    if let Some(p) = panel {
        std::thread::spawn(move || p.logout());
    }
    app.spawn(async move |cx| {
        let _ = cx.secure_storage().delete(KEY_TOKEN).await;
    });
    app.navigate_root("/");
}

impl Render for Login {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let body = if self.resuming {
            div()
                .items_center()
                .gap(12.)
                .child(ui::spinner().label(t!("login.resuming")))
        } else {
            let mut card = state::card(&t)
                .w_full()
                .max_w(px(440.))
                .gap(14.)
                .child(
                    ui::text_field(t!("login.address"), &self.url)
                        .placeholder("srv123456.hstgr.cloud")
                        .helper(t!("login.address_helper"))
                        .keyboard(Keyboard::Url)
                        .capitalize(Capitalize::None)
                        .autocorrect(false)
                        .on_input(
                            cx.listener(|this, e: &InputEvent, _| this.url = e.value.clone()),
                        ),
                )
                .child(
                    ui::text_field(t!("login.username"), &self.user)
                        .capitalize(Capitalize::None)
                        .autocorrect(false)
                        .on_input(
                            cx.listener(|this, e: &InputEvent, _| this.user = e.value.clone()),
                        ),
                )
                .child(
                    ui::text_field(t!("login.password"), &self.password)
                        .secure()
                        .return_key(ReturnKey::Go)
                        .on_input(
                            cx.listener(|this, e: &InputEvent, _| this.password = e.value.clone()),
                        )
                        .on_submit(cx.listener(|this, _, cx| this.submit(cx))),
                );
            if self.needs_code {
                card = card.child(
                    ui::text_field(t!("login.two_factor"), &self.code)
                        .placeholder("123456")
                        .keyboard(Keyboard::Number)
                        .return_key(ReturnKey::Go)
                        .on_input(
                            cx.listener(|this, e: &InputEvent, _| this.code = e.value.clone()),
                        )
                        .on_submit(cx.listener(|this, _, cx| this.submit(cx))),
                );
            }
            card = card
                .child(ui::switch(t!("login.remember"), self.remember).on_change(
                    cx.listener(|this, e: &ChangeEvent, _| this.remember = e.checked()),
                ));
            if let Some(err) = &self.error {
                card = card.child(text(err.clone()).text_size(13.).text_color(t.danger));
            }
            card = card.child(
                ui::button(if self.busy {
                    t!("login.signing_in")
                } else {
                    t!("login.sign_in")
                })
                .full_width()
                .disabled(self.busy)
                .on_click(cx.listener(|this, _, cx| this.submit(cx))),
            );
            div().w_full().items_center().child(card)
        };
        screen(t!("login.title")).bare().bg(t.background).child(
            scroll().child(
                div()
                    .min_h(relative(1.))
                    .w_full()
                    .items_center()
                    .justify_center()
                    .p(24.)
                    .gap(20.)
                    .child(
                        div()
                            .items_center()
                            .gap(6.)
                            .child(text("PanelKit").text_size(28.).semibold())
                            .child(text(t!("login.tagline")).text_size(15.).text_color(t.muted)),
                    )
                    .child(body)
                    .child(
                        div()
                            .items_center()
                            .gap(4.)
                            .child(
                                div().flex_row().justify_center().child(
                                    ui::button(t!("prefs.title"))
                                        .ghost()
                                        .small()
                                        .link("/preferences"),
                                ),
                            )
                            .child(text(t!("login.footer")).text_size(11.).text_color(t.muted)),
                    ),
            ),
        )
    }
}
