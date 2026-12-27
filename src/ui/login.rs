//! Sign-in screen: GitHub device flow, a GitHub CLI token, or a personal access token.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui::{div, prelude::*, px, ClipboardItem, Context, FontWeight, Window};

use super::app::App;
use super::theme::{Theme, MONO};
use super::widgets::{button, card, open_url, Kind};
use crate::backend::{auth, jobs, update};

const NEW_TOKEN_URL: &str = "https://github.com/settings/tokens/new?scopes=repo,read:user,read:org&description=Akulav%20Tracker";

impl App {
    pub fn login_page(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(login) = self.login_state() else { return div().into_any_element() };
        let (busy, error, device, gh) = (login.busy, login.error.clone(), login.device.clone(), login.gh_token.is_some());
        let stored = login.stored.clone().filter(|_| !busy);
        let client = auth::client_id();

        let hero = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .child(gpui::img(super::widgets::app_icon()).size(px(48.)))
            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("Akulav Tracker"))
            .child(div().text_color(t.text2).child("Every GitHub repository you own at a glance, and which ones need attention."));

        let mut c = card(t).w(px(420.)).p(px(20.)).gap(px(12.));
        if let Some(dc) = device {
            let code = dc.user_code.clone();
            let uri = dc.verification_uri.clone();
            c = c
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Enter this code on GitHub"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(div().flex_1().text_size(px(26.)).font_family(MONO).font_weight(FontWeight::BOLD).child(code.clone()))
                        .child(button("copy-code", "Copy", Kind::Secondary, true, t).on_click(cx.listener(move |app, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                            app.toast(super::app::ToastKind::Success, "Code copied", "");
                            cx.notify();
                        }))),
                )
                .child(button("open-device", "Open github.com/login/device", Kind::Primary, true, t).on_click(move |_, _, _| open_url(&uri)))
                .child(div().text_size(px(12.5)).text_color(t.text3).child("Waiting for you to approve it in the browser…"))
                .child(button("cancel-device", "Cancel", Kind::Ghost, true, t).on_click(cx.listener(|app, _, _, cx| {
                    if let Some(l) = app.login_mut() {
                        l.cancel.store(true, Ordering::Relaxed);
                        l.device = None;
                        l.busy = false;
                    }
                    cx.notify();
                })));
        } else {
            // The keychain has a sign-in that couldn't be checked (no network, GitHub down).
            if let Some(token) = stored {
                c = c.child(button("retry", "Try again with the saved sign-in", Kind::Primary, true, t).on_click(cx.listener(move |app, _, _, cx| {
                    app.sign_in_with_stored(token.clone());
                    cx.notify();
                })));
            }
            if let Some(id) = client {
                c = c.child(button("device", "Sign in with GitHub", Kind::Primary, !busy, t).on_click(cx.listener(move |app, _, _, cx| {
                    let cancel = Arc::new(AtomicBool::new(false));
                    if let Some(l) = app.login_mut() {
                        l.busy = true;
                        l.error = None;
                        l.cancel = cancel.clone();
                    }
                    jobs::sign_in_with_device(app.rt.handle(), app.bus.clone(), app.http.clone(), id.clone(), cancel);
                    cx.notify();
                })));
            }
            if gh {
                c = c
                    .child(button("gh", "Use my GitHub CLI sign-in", if client_id_set() { Kind::Secondary } else { Kind::Primary }, !busy, t).on_click(
                        cx.listener(|app, _, _, cx| {
                            let token = app.login_state().and_then(|l| l.gh_token.clone());
                            if let (Some(token), Some(l)) = (token, app.login_mut()) {
                                l.busy = true;
                                l.error = None;
                                jobs::sign_in_with_token(app.rt.handle(), app.bus.clone(), app.http.clone(), token);
                            }
                            cx.notify();
                        }),
                    ))
                    .child(div().text_size(px(12.)).text_color(t.text3).child("The gh command is signed in on this computer: its token is reused, and kept in your system's keychain."));
            }
            c = c
                .child(div().h(px(1.)).bg(t.line))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child("Personal access token"))
                .child(self.token.render("token", None, t, window))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().id("new-token").text_size(px(12.5)).text_color(t.info).cursor_pointer().child("Create a token").on_click(|_, _, _| open_url(NEW_TOKEN_URL)))
                        .child(div().flex_1())
                        .child(button("pat", if busy { "Signing in…" } else { "Sign in" }, Kind::Secondary, !busy && !self.token.text().is_empty(), t).on_click(
                            cx.listener(|app, _, _, cx| app.sign_in_with_pasted(cx)),
                        )),
                )
                .child(div().text_size(px(12.)).text_color(t.text3).child(
                    "Scopes: repo (private repositories' statistics), read:user, read:org. The token is kept only in your system's keychain, never in a file or a log.",
                ));
        }
        if let Some(e) = error {
            c = c.child(div().text_size(px(12.5)).text_color(t.bad).child(e));
        }
        div()
            .id("login")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(22.))
            .p(px(24.))
            .child(hero)
            .child(c)
            .child(div().text_size(px(11.5)).text_color(t.text3).child(format!("Version {} · Made with ♥ by {}", update::CURRENT_VERSION, update::AUTHOR)))
            .into_any_element()
    }
}

fn client_id_set() -> bool {
    auth::client_id().is_some()
}
