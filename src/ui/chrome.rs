//! Around the pages: the sidebar, the status bar, toasts, the confirm and update dialogs, and the (Linux/macOS)
//! install screen.

use chrono::Utc;
use gpui::{div, img, prelude::*, px, AnyElement, Context, FontWeight, SharedString, Stateful, Window};

use super::app::{App, Confirm, Filter, Page, ToastKind, UpdateState};
use super::icons::{icon, Icon};
use super::theme::Theme;
use super::widgets::{button, button_with, card, dot, kbd, open_url, spacer, tip, Kind, OneLine};
use crate::backend::install::{self, Offer};
use crate::backend::{auth, stats, update};

/// A sidebar entry: page, icon, label, and a count with its colour.
type NavItem = (Page, Icon, &'static str, Option<(String, gpui::Rgba)>);

/// Repositories listed under "Recent" in the sidebar.
const RECENT: usize = 8;

impl App {
    pub fn sidebar(&mut self, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.derived();
        let nav: Vec<NavItem> = vec![
            (Page::Overview, Icon::Overview, "Overview", None),
            (Page::Repos, Icon::Repo, "Repositories", Some((d.all.len().to_string(), t.text3))),
            (Page::Maintenance, Icon::Pulse, "Maintenance", (d.attention > 0).then(|| (d.attention.to_string(), t.warn))),
            (Page::Settings, Icon::Settings, "Settings", None),
        ];
        let user = self.session().map(|s| s.user.clone()).unwrap_or_default();
        let avatar = self.avatar(&user.avatar_url);
        let (hover, on_bg) = (t.surface2, t.surface3);

        let brand = div()
            .h(px(44.))
            .flex_none()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(img(super::widgets::app_icon()).size(px(20.)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Akulav Tracker"));

        let jump = div()
            .id("jump")
            .h(px(28.))
            .flex_none()
            .px(px(8.))
            .mb(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(t.line2)
            .bg(t.surface)
            .text_size(px(12.5))
            .text_color(t.text3)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(icon(Icon::Search, 14., t.text3))
            .child(div().flex_1().child("Jump to…"))
            .child(kbd(t, "Ctrl K"))
            .on_click(cx.listener(|app, _, window, cx| {
                app.open_palette(window);
                cx.notify();
            }));

        let row = |id: gpui::ElementId, on: bool| -> Stateful<gpui::Div> {
            div()
                .id(id)
                .h(px(28.))
                .flex_none()
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(on, |d| d.bg(on_bg).text_color(t.text))
                .when(!on, move |d| d.text_color(t.text2).hover(move |s| s.bg(hover)))
        };
        let mut items = div().flex().flex_col().flex_none().gap(px(1.));
        for (i, (page, ic, label, badge)) in nav.into_iter().enumerate() {
            let on = self.page == page;
            items = items.child(
                row(("nav", i).into(), on)
                    .child(icon(ic, 15., if on { t.text } else { t.text3 }))
                    .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(label))
                    .when_some(badge, |d, (b, c)| d.child(div().text_size(px(11.5)).text_color(c).child(b)))
                    .tooltip(tip(vec![label.into(), format!("Ctrl+{}", i + 1)], t.dark))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.go(page);
                        cx.notify();
                    })),
            );
        }

        let mut recent = div().id("recent").flex().flex_col().flex_1().min_h(px(0.)).overflow_y_scroll().gap(px(1.));
        if !d.all.is_empty() {
            recent = recent.child(div().px(px(8.)).pt(px(14.)).pb(px(4.)).text_size(px(11.)).text_color(t.text3).child("Recent"));
        }
        for (i, r) in d.all.iter().filter(|r| !r.archived).take(RECENT).enumerate() {
            let id = r.id;
            recent = recent.child(
                row(("recent", i).into(), self.page == Page::Repo(id))
                    .child(div().w(px(15.)).flex_none().flex().justify_center().child(dot(t.freshness(r.fresh), 7.)))
                    .child(div().flex_1().min_w(px(0.)).one_line().text_size(px(12.5)).child(r.name.clone()))
                    .when(r.failing(), |d| d.child(icon(Icon::Cross, 13., t.bad)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.open_repo(id);
                        cx.notify();
                    })),
            );
        }

        let url = user.html_url.clone();
        let me = row("me".into(), false)
            .child(match avatar {
                Some(a) => img(a).size(px(18.)).rounded(px(9.)).into_any_element(),
                None => icon(Icon::User, 15., t.text3).into_any_element(),
            })
            .child(div().flex_1().min_w(px(0.)).one_line().text_size(px(12.5)).child(user.name.clone().unwrap_or_else(|| user.login.clone())))
            .tooltip(tip(vec![format!("@{}", user.login), "Open your GitHub profile".into()], t.dark))
            .on_click(move |_, _, _| open_url(&url));

        div()
            .w(px(208.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .px(px(8.))
            .pb(px(8.))
            .bg(t.chrome)
            .border_r_1()
            .border_color(t.line)
            .child(brand)
            .child(jump)
            .child(items)
            .child(recent)
            .child(me)
    }

    /// A thin line over the page while a sync runs.
    pub fn sync_progress(&self, t: Theme) -> Option<gpui::Div> {
        let s = &self.sync;
        // (a sliver at first: the repositories are being listed)
        let share = if s.total > 0 { s.done as f32 / s.total as f32 } else { 0.0 };
        s.running.then(|| div().absolute().top_0().left_0().h(px(2.)).w(gpui::relative(share.clamp(0.04, 1.0))).bg(t.accent))
    }

    /// The bottom line: sync, failing CI and what needs attention on the left; update, API budget and
    /// version on the right.
    pub fn status_bar(&mut self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.derived();
        let hover = t.surface3;
        let item = |id: &'static str, ic: Option<(Icon, gpui::Rgba)>, text: SharedString, color: gpui::Rgba| {
            div()
                .id(id)
                .h_full()
                .px(px(7.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .text_color(color)
                .children(ic.map(|(i, c)| icon(i, 13., c)))
                .child(text)
        };
        let click = move |d: Stateful<gpui::Div>| d.cursor_pointer().hover(move |s| s.bg(hover));

        let now = Utc::now();
        let synced = self.synced_at.map(|s| format!("Synced {}", stats::ago(s, now))).unwrap_or_else(|| "Not synced yet".into());
        let (sync_text, sync_color, mut sync_tip) = if self.sync.running {
            let text = if self.sync.total > 0 { format!("Syncing {} of {}", self.sync.done, self.sync.total) } else { "Syncing…".into() };
            (text, t.accent, vec!["Reading from GitHub".to_string()])
        } else if let Some(e) = &self.sync.error {
            ("Sync failed".to_string(), t.bad, vec![super::charts::truncate(e, 200), synced, "Click to try again".into()])
        } else {
            (synced, t.text2, vec!["Sync now".to_string(), "F5 or Ctrl+R".into()])
        };
        if !self.sync.running {
            sync_tip.push("With Shift: read everything again".into());
        }
        let sync = click(item("st-sync", Some((Icon::Sync, sync_color)), sync_text.into(), sync_color)).tooltip(tip(sync_tip, t.dark)).on_click(cx.listener(
            |app, e: &gpui::ClickEvent, _, cx| {
                app.start_sync(e.modifiers().shift);
                cx.notify();
            },
        ));

        let ci = (d.failing > 0).then(|| {
            click(item("st-ci", Some((Icon::Cross, t.bad)), format!("{} failing", d.failing).into(), t.text2))
                .tooltip(tip(vec!["Failing CI".into(), "Show these repositories".into()], t.dark))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.show_filter(Filter::FailingCi);
                    cx.notify();
                }))
        });
        let attention = (d.attention > 0).then(|| {
            click(item("st-att", Some((Icon::Warning, t.warn)), format!("{} need attention", d.attention).into(), t.text2))
                .tooltip(tip(vec!["No commit for three months or more".into(), "Open Maintenance".into()], t.dark))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.go(Page::Maintenance);
                    cx.notify();
                }))
        });

        let update_item = match &self.update {
            UpdateState::Available(i) => Some((format!("Update to {}", i.version), t.accent)),
            UpdateState::Downloading { done, total, .. } => {
                Some((if *total > 0 { format!("Downloading {:.0}%", *done as f32 * 100.0 / *total as f32) } else { "Downloading update…".into() }, t.info))
            }
            UpdateState::Ready { .. } => Some(("Restart to update".into(), t.accent)),
            UpdateState::Failed { info: Some(_), .. } => Some(("Update failed".into(), t.bad)),
            _ => None,
        }
        .map(|(text, c)| {
            click(item("st-update", Some((Icon::Download, c)), text.into(), c)).on_click(cx.listener(|app, _, _, cx| {
                app.show_update_dialog = true;
                cx.notify();
            }))
        });

        let rate = self.session().map(|s| s.api.rate.remaining.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(-1);
        let hits = self.http_cache.hits.load(std::sync::atomic::Ordering::Relaxed);
        let budget = (rate >= 0).then(|| {
            item("st-rate", None, format!("{} API calls left", stats::grouped(rate as u64)).into(), if rate < 100 { t.warn } else { t.text3 })
                .tooltip(tip(vec!["GitHub's hourly limit".into(), format!("{hits} answers this session came from the cache, which is free")], t.dark))
        });

        div()
            .h(px(24.))
            .flex_none()
            .w_full()
            .px(px(6.))
            .flex()
            .items_center()
            .bg(t.chrome)
            .border_t_1()
            .border_color(t.line)
            .text_size(px(11.5))
            .child(sync)
            .children(ci)
            .children(attention)
            .child(spacer())
            .children(update_item)
            .children(budget)
            .child(item("st-version", None, format!("v{}", update::CURRENT_VERSION).into(), t.text3))
    }

    pub fn overlays(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        out.extend(self.palette_overlay(t, window, cx));
        if !self.toasts.is_empty() {
            let mut stack = div().absolute().bottom(px(36.)).right(px(12.)).w(px(340.)).flex().flex_col().gap(px(8.));
            for (i, toast) in self.toasts.iter().enumerate() {
                let (c, ic) = match toast.kind {
                    ToastKind::Info => (t.info, Icon::Info),
                    ToastKind::Success => (t.good, Icon::Check),
                    ToastKind::Warning => (t.warn, Icon::Warning),
                    ToastKind::Error => (t.bad, Icon::Cross),
                };
                let repo = toast.repo;
                stack = stack.child(
                    div()
                        .id(("toast", i))
                        .flex()
                        .gap(px(10.))
                        .p(px(10.))
                        .rounded(px(8.))
                        .bg(t.surface)
                        .border_1()
                        .border_color(t.line2)
                        .shadow_lg()
                        .cursor_pointer()
                        .occlude()
                        .child(div().pt(px(2.)).child(icon(ic, 15., c)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(toast.title.clone()))
                                .when(!toast.body.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t.text2).child(toast.body.clone()))),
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
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_color(t.text2).child(body))
                .when(ask_data, |d| {
                    d.child(
                        div()
                            .id("deldata")
                            .flex()
                            .gap(px(8.))
                            .cursor_pointer()
                            .items_center()
                            .child(super::widgets::checkbox(t, delete_data))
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
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(format!("Version {}", info.version)))
            .child(div().text_color(t.text2).child(format!("You have {}. {how}", update::CURRENT_VERSION)));
        if !info.notes_url.is_empty() {
            let url = info.notes_url.clone();
            d = d.child(div().id("notes").text_color(t.info).cursor_pointer().child("What's new").on_click(move |_, _, _| open_url(&url)));
        }
        let actions = div().flex().justify_end().gap(px(8.)).child(button("later", "Later", Kind::Ghost, true, t).on_click(cx.listener(|app, _, _, cx| {
            app.show_update_dialog = false;
            cx.notify();
        })));
        let actions = match state {
            UpdateState::Downloading { done, total, .. } => {
                let pct = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                d = d.child(
                    div().h(px(4.)).w_full().rounded(px(2.)).bg(t.surface3).child(div().h_full().w(gpui::relative(pct)).rounded(px(2.)).bg(t.accent)),
                );
                actions
            }
            UpdateState::Ready { info, path } => {
                d = d.child(div().text_color(t.good).font_weight(FontWeight::SEMIBOLD).child("Downloaded and verified (SHA-256)"));
                actions.child(button_with("apply", Some(Icon::Sync), "Restart & update", Kind::Primary, true, t).on_click(cx.listener(move |app, _, window, cx| {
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
                actions.child(button_with("download", Some(Icon::Download), "Download update", Kind::Primary, true, t).on_click(cx.listener(move |app, _, _, cx| {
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
            .child(div().text_size(px(12.)).text_color(t.text3).child(format!("Version {} · made by {}", update::CURRENT_VERSION, update::AUTHOR)))
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(if updating { "Update Akulav Tracker" } else { "Install Akulav Tracker" }));
        match &offer {
            Offer::Install { .. } => {
                c = c
                    .child(div().text_color(t.text2).child("Choose a folder. The app and its data (cache, settings) go there, and updates keep using it."))
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child("Install folder"))
                    .child(self.install_dir.render("install-dir", None, t, window))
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
                        Offer::Install { .. } => install::parse_install_dir(app.install_dir.text())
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
