//! Around the pages: the sidebar, toasts, the confirm and update dialogs, and the (Linux/macOS) install screen.

use chrono::Utc;
use gpui::{div, img, prelude::*, px, AnyElement, Context, FontWeight, Window};

use super::app::{App, Confirm, Page, ToastKind, UpdateState};
use super::theme::Theme;
use super::widgets::{button, card, chip, open_url, Kind};
use crate::backend::install::{self, Offer};
use crate::backend::{auth, stats, update};

/// A sidebar entry: page, icon, label, and a count with its colour.
type NavItem = (Page, &'static str, &'static str, Option<(String, gpui::Rgba)>);

impl App {
    pub fn sidebar(&mut self, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let attention = self.attention_count();
        let failing = self.failing().len();
        let nav: Vec<NavItem> = vec![
            (Page::Overview, "▦", "Overview", None),
            (Page::Repos, "⑂", "Repositories", Some((self.repos.len().to_string(), t.text3))),
            (Page::Maintenance, "♥", "Maintenance", (attention > 0).then(|| (attention.to_string(), t.warn))),
            (Page::Settings, "⚙", "Settings", None),
        ];
        let current = match self.page {
            Page::Repo(_) => Page::Repos,
            p => p,
        };
        let user = self.session().map(|s| s.user.clone()).unwrap_or_default();
        let avatar = self.avatar(&user.avatar_url);

        let brand = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(6.))
            .child(img(super::widgets::app_icon()).size(px(36.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child("Akulav Tracker"))
                    .child(div().text_size(px(11.5)).text_color(t.text3).child("GitHub at a glance")),
            );

        let mut items = div().flex().flex_col().gap(px(2.));
        for (i, (page, icon, label, badge)) in nav.into_iter().enumerate() {
            let on = current == page;
            let (hover, accent_soft) = (t.surface2, t.accent_soft);
            items = items.child(
                div()
                    .id(("nav", i))
                    .h(px(38.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(accent_soft).text_color(t.text))
                    .when(!on, move |d| d.text_color(t.text2).hover(move |s| s.bg(hover)))
                    .child(div().w(px(18.)).text_center().text_color(if on { t.accent } else { t.text3 }).child(icon.to_string()))
                    .child(div().flex_1().font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).child(label.to_string()))
                    .when_some(badge, |d, (b, c)| d.child(div().text_size(px(11.5)).text_color(c).child(b)))
                    .child(div().text_size(px(11.)).text_color(t.text3).child(format!("Ctrl+{}", i + 1)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.go(page);
                        cx.notify();
                    })),
            );
        }

        // Failing CI: a red line that opens the filtered list.
        let ci_alert = (failing > 0).then(|| {
            div()
                .id("ci-alert")
                .mx(px(4.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(10.))
                .border_1()
                .border_color(t.bad)
                .text_color(t.bad)
                .text_size(px(12.5))
                .cursor_pointer()
                .child(format!("✕ CI failing in {failing} repositor{}", if failing == 1 { "y" } else { "ies" }))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.list.filter = super::app::Filter::FailingCi;
                    app.list.selected = 0;
                    app.go(Page::Repos);
                    cx.notify();
                }))
        });

        let now = Utc::now();
        let (sync_title, sync_sub, sync_color) = if self.sync.running {
            let sub = if self.sync.total > 0 { format!("{} of {} repositories", self.sync.done, self.sync.total) } else { "Listing repositories…".into() };
            ("Syncing…".to_string(), sub, t.accent)
        } else if let Some(e) = &self.sync.error {
            ("Sync failed".to_string(), super::charts::truncate(e, 60), t.bad)
        } else {
            let when = self.synced_at.map(|s| format!("Synced {}", stats::ago(s, now))).unwrap_or_else(|| "Not synced yet".into());
            (when, "F5 or Ctrl+R to refresh".into(), t.text)
        };
        let rate = self.session().map(|s| s.api.rate.remaining.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(-1);
        let cache_hits = self.http_cache.hits.load(std::sync::atomic::Ordering::Relaxed);
        let running = self.sync.running;
        let sync = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(10.))
            .rounded(px(12.))
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(sync_color).child(sync_title))
                    .child(div().text_size(px(11.5)).text_color(t.text3).child(sync_sub))
                    .when(rate >= 0, |d| {
                        d.child(div().text_size(px(11.)).text_color(t.text3).child(format!("{rate} API calls left · {cache_hits} answered from cache")))
                    }),
            )
            .child(
                button("sync", "↻", Kind::Secondary, !running, t)
                    .w(px(34.))
                    .px(px(0.))
                    .tooltip(super::widgets::tip(vec!["Sync now".into(), "Shift+click: read everything again".into()], t.dark))
                    .on_click(cx.listener(|app, e: &gpui::ClickEvent, _, cx| {
                        app.start_sync(e.modifiers().shift);
                        cx.notify();
                    })),
            );

        let update_chip = match &self.update {
            UpdateState::Available(i) => Some((format!("Update {} available", i.version), t.warn)),
            UpdateState::Downloading { done, total, .. } => {
                Some((if *total > 0 { format!("Downloading {:.0}%", *done as f32 * 100.0 / *total as f32) } else { "Downloading update…".into() }, t.info))
            }
            UpdateState::Ready { .. } => Some(("Restart to update".into(), t.good)),
            UpdateState::Failed { info: Some(_), .. } => Some(("Update failed".into(), t.bad)),
            _ => None,
        }
        .map(|(text, c)| {
            div().id("update-chip").cursor_pointer().child(chip(t, format!("↑ {text}"), c)).on_click(cx.listener(|app, _, _, cx| {
                app.show_update_dialog = true;
                cx.notify();
            }))
        });

        let me = div()
            .id("me")
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(6.))
            .cursor_pointer()
            .child(match avatar {
                Some(a) => img(a).size(px(30.)).rounded(px(15.)).into_any_element(),
                None => div().size(px(30.)).rounded(px(15.)).bg(t.surface3).into_any_element(),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(user.name.clone().unwrap_or_else(|| user.login.clone())))
                    .child(div().text_size(px(11.5)).text_color(t.text3).child(format!("@{} · v{}", user.login, update::CURRENT_VERSION))),
            )
            .on_click(move |_, _, _| open_url(&user.html_url));

        div()
            .w(px(256.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(14.))
            .border_r_1()
            .border_color(t.line)
            .child(brand)
            .child(items)
            .children(ci_alert)
            .child(div().flex_1())
            .children(update_chip)
            .child(sync)
            .child(me)
    }

    pub fn overlays(&mut self, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if !self.toasts.is_empty() {
            let mut stack = div().absolute().bottom(px(16.)).right(px(16.)).w(px(360.)).flex().flex_col().gap(px(8.));
            for (i, toast) in self.toasts.iter().enumerate() {
                let (c, icon) = match toast.kind {
                    ToastKind::Info => (t.info, "ℹ"),
                    ToastKind::Success => (t.good, "✓"),
                    ToastKind::Warning => (t.warn, "!"),
                    ToastKind::Error => (t.bad, "✕"),
                };
                let repo = toast.repo;
                stack = stack.child(
                    div()
                        .id(("toast", i))
                        .flex()
                        .gap(px(10.))
                        .p(px(12.))
                        .rounded(px(12.))
                        .bg(t.surface)
                        .border_1()
                        .border_color(t.line2)
                        .shadow_lg()
                        .cursor_pointer()
                        .child(div().text_color(c).font_weight(FontWeight::BOLD).child(icon))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(toast.title.clone()))
                                .when(!toast.body.is_empty(), |d| d.child(div().text_size(px(12.5)).text_color(t.text2).child(toast.body.clone()))),
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(id) = repo {
                                app.open_repo(id);
                            }
                            if i < app.toasts.len() {
                                app.toasts.remove(i);
                            }
                            cx.notify();
                        })),
                );
            }
            out.push(stack.into_any_element());
        }
        if let Some(c) = &self.confirm {
            let (title, body, action) = match c {
                Confirm::SignOut => ("Sign out?", "Your token and the cached repository data are removed from this computer.".to_string(), "Sign out"),
                Confirm::ClearCache => ("Clear the cache?", "Everything is read from GitHub again on the next sync (uses more of your API limit once).".to_string(), "Clear"),
                Confirm::Uninstall { .. } => (
                    "Uninstall Akulav Tracker?",
                    if install::UNINSTALL_ASKS_ABOUT_DATA {
                        "The uninstaller starts and this window closes. It asks whether to keep your cache and settings.".to_string()
                    } else {
                        format!("Removes the app from {}.", install::installed_root().map(|r| r.display().to_string()).unwrap_or_default())
                    },
                    "Uninstall",
                ),
            };
            let delete_data = matches!(c, Confirm::Uninstall { delete_data: true });
            let ask_data = matches!(c, Confirm::Uninstall { .. }) && !install::UNINSTALL_ASKS_ABOUT_DATA;
            let dialog = card(t)
                .w(px(420.))
                .shadow_lg()
                .child(div().text_size(px(19.)).font_weight(FontWeight::BOLD).child(title))
                .child(div().text_color(t.text2).child(body))
                .when(ask_data, |d| {
                    d.child(
                        div()
                            .id("deldata")
                            .flex()
                            .gap(px(8.))
                            .cursor_pointer()
                            .child(if delete_data { "☑" } else { "☐" })
                            .child("Also delete the cache, settings and saved sign-in")
                            .on_click(cx.listener(|app, _, _, cx| {
                                if let Some(Confirm::Uninstall { delete_data }) = &mut app.confirm {
                                    *delete_data = !*delete_data;
                                }
                                cx.notify();
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(button("cancel", "Cancel", Kind::Ghost, true, t).on_click(cx.listener(|app, _, _, cx| {
                            app.confirm = None;
                            cx.notify();
                        })))
                        .child(button("confirm", action, Kind::Danger, true, t).on_click(cx.listener(|app, _, window, cx| {
                            match app.confirm.take() {
                                Some(Confirm::SignOut) => app.sign_out(),
                                Some(Confirm::ClearCache) => app.clear_cache(),
                                Some(Confirm::Uninstall { delete_data }) => {
                                    if delete_data {
                                        auth::store::clear(&app.root);
                                    }
                                    match install::uninstall(delete_data) {
                                        Ok(()) => {
                                            app.skip_save = true;
                                            window.remove_window();
                                        }
                                        Err(e) => app.toast(ToastKind::Error, "Uninstall failed", format!("{e:#}")),
                                    }
                                }
                                None => {}
                            }
                            cx.notify();
                        }))),
                );
            out.push(modal(t, dialog).into_any_element());
        }
        if self.show_update_dialog {
            if let Some(d) = self.update_dialog(t, cx) {
                out.push(modal(t, d).into_any_element());
            }
        }
        out
    }

    fn update_dialog(&mut self, t: Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let state = self.update.clone();
        let info = state.info().cloned()?;
        let how = if cfg!(windows) {
            "It downloads in the background, installs into the same folder and restarts the app. Nothing to click through."
        } else {
            "It downloads in the background and replaces this app in place, then restarts it."
        };
        let mut d = card(t)
            .w(px(460.))
            .shadow_lg()
            .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).child(format!("Version {}", info.version)))
            .child(div().text_color(t.text2).child(format!("You have {}. {how}", update::CURRENT_VERSION)));
        if !info.notes_url.is_empty() {
            let url = info.notes_url.clone();
            d = d.child(div().id("notes").text_color(t.info).cursor_pointer().child("What's new ↗").on_click(move |_, _, _| open_url(&url)));
        }
        let actions = div().flex().justify_end().gap(px(8.)).child(button("later", "Later", Kind::Ghost, true, t).on_click(cx.listener(|app, _, _, cx| {
            app.show_update_dialog = false;
            cx.notify();
        })));
        let actions = match state {
            UpdateState::Downloading { done, total, .. } => {
                let pct = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                d = d.child(
                    div().h(px(6.)).w_full().rounded(px(3.)).bg(t.surface3).child(div().h_full().w(gpui::relative(pct)).rounded(px(3.)).bg(t.accent)),
                );
                actions
            }
            UpdateState::Ready { info, path } => {
                d = d.child(div().text_color(t.good).font_weight(FontWeight::SEMIBOLD).child("✓ Downloaded and verified (SHA-256)"));
                actions.child(button("apply", "Restart & update", Kind::Primary, true, t).on_click(cx.listener(move |app, _, window, cx| {
                    match install::apply_update(&path, &info.sha256) {
                        Ok(()) => {
                            app.skip_save = true;
                            window.remove_window();
                        }
                        Err(e) => app.update = UpdateState::Failed { info: Some(info.clone()), error: format!("{e:#}") },
                    }
                    cx.notify();
                })))
            }
            UpdateState::Failed { error, .. } => {
                d = d.child(div().text_color(t.bad).text_size(px(12.5)).child(error));
                let i = info.clone();
                actions.child(button("retry", "Try again", Kind::Primary, true, t).on_click(cx.listener(move |app, _, _, cx| {
                    app.start_update_download(i.clone());
                    cx.notify();
                })))
            }
            _ => {
                let i = info.clone();
                actions.child(button("download", "Download update", Kind::Primary, true, t).on_click(cx.listener(move |app, _, _, cx| {
                    app.start_update_download(i.clone());
                    cx.notify();
                })))
            }
        };
        Some(d.child(actions))
    }

    pub fn install_screen(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let offer = self.install_offer.clone();
        let updating = matches!(offer, Offer::Update { .. });
        let mut c = card(t)
            .w(px(540.))
            .p(px(28.))
            .child(div().text_size(px(11.5)).text_color(t.accent).child(format!("VERSION {} · MADE BY {}", update::CURRENT_VERSION, update::AUTHOR.to_uppercase())))
            .child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).child(if updating { "Update Akulav Tracker" } else { "Install Akulav Tracker" }));
        match &offer {
            Offer::Install { .. } => {
                c = c
                    .child(div().text_color(t.text2).child("Choose a folder. The app and its data (cache, settings) go there, and updates keep using it."))
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child("Install folder"))
                    .child(self.install_dir.render("install-dir", t, window))
                    .child(div().text_size(px(12.)).text_color(t.text3).child(if cfg!(target_os = "macos") {
                        "Creates Akulav Tracker.app in this folder."
                    } else {
                        "Also adds an app-menu entry, a Desktop shortcut and the akulav-tracker command."
                    }));
            }
            Offer::Update { root, installed } => {
                let from = installed.as_deref().map(|v| format!("version {v}")).unwrap_or_else(|| "an older version".into());
                c = c.child(div().text_color(t.text2).child(format!(
                    "Akulav Tracker {from} is installed in {}. Update it to {}? Your settings and cache stay where they are.",
                    root.display(),
                    update::CURRENT_VERSION
                )));
            }
            Offer::None => {}
        }
        if let Some(e) = &self.install_error {
            c = c.child(div().text_color(t.bad).text_size(px(12.5)).child(e.clone()));
        }
        c = c.child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(button("skip", "Just run it", Kind::Ghost, true, t).on_click(cx.listener(|app, _, _, cx| {
                    app.install_offer = Offer::None;
                    app.start_normally();
                    cx.notify();
                })))
                .child(button("install", if updating { "Update" } else { "Install" }, Kind::Primary, true, t).on_click(cx.listener(|app, _, window, cx| {
                    let result = match app.install_offer.clone() {
                        Offer::Install { .. } => install::parse_install_dir(&app.install_dir.text)
                            .and_then(|dir| install::install_and_launch(&dir, &["--installed"]).map_err(|e| format!("Could not install: {e:#}"))),
                        Offer::Update { root, installed } => {
                            let from = installed.unwrap_or_default();
                            let args: Vec<&str> = if from.is_empty() { Vec::new() } else { vec!["--updated-from", from.as_str()] };
                            install::install_and_launch(&root, &args).map_err(|e| format!("Could not update: {e:#}"))
                        }
                        Offer::None => return,
                    };
                    match result {
                        Ok(()) => {
                            app.skip_save = true;
                            window.remove_window();
                        }
                        Err(e) => app.install_error = Some(e),
                    }
                    cx.notify();
                }))),
        );
        div().size_full().flex().items_center().justify_center().child(c)
    }
}

/// A dialog centred over a dimmed window.
fn modal(t: Theme, dialog: gpui::Div) -> gpui::Stateful<gpui::Div> {
    let scrim = if t.dark { gpui::rgba(0x00000099) } else { gpui::rgba(0x0a102052) };
    div().id("scrim").occlude().absolute().inset_0().bg(scrim).flex().items_center().justify_center().child(dialog)
}
