//! Settings: account, sync, updates, alerts, install and about.

use chrono::Utc;
use gpui::{div, img, prelude::*, px, AnyElement, Context, Div, FontWeight, SharedString, Window};

use super::app::{App, Confirm, UpdateState};
use super::overview::{page, row2};
use super::theme::Theme;
use super::widgets::{button, card, card_head, open_url, page_header, Kind};
use crate::backend::settings::Settings;
use crate::backend::{demo, install, stats, update};

/// A switch row: label, note, and its state; clicking flips `get`/`set` on the settings.
fn switch(t: Theme, id: &'static str, label: &str, note: &str, on: bool) -> gpui::Stateful<Div> {
    let knob = div().size(px(16.)).rounded(px(8.)).bg(gpui::rgb(0xffffff));
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .py(px(6.))
        .cursor_pointer()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .child(div().child(label.to_string()))
                .child(div().text_size(px(12.)).text_color(t.text3).child(note.to_string())),
        )
        .child(
            div()
                .w(px(38.))
                .h(px(22.))
                .px(px(3.))
                .rounded(px(11.))
                .flex()
                .items_center()
                .when(on, |d| d.bg(t.accent).justify_end())
                .when(!on, |d| d.bg(t.surface3))
                .child(knob),
        )
}

type Click = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>;

fn toggle(cx: &mut Context<App>, flip: fn(&mut Settings)) -> Click {
    Box::new(cx.listener(move |app, _, _, cx| {
        flip(&mut app.settings);
        app.mark_dirty();
        cx.notify();
    }))
}

impl App {
    pub fn settings_page(&mut self, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Utc::now();
        let user = self.session().map(|s| s.user.clone()).unwrap_or_default();
        let avatar = self.avatar(&user.avatar_url);
        let s = self.settings.clone();

        let account = card(t)
            .child(card_head(t, "☺", "Account", "the GitHub account this app reads"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(match avatar {
                        Some(a) => img(a).size(px(44.)).rounded(px(22.)).into_any_element(),
                        None => div().size(px(44.)).rounded(px(22.)).bg(t.surface3).into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(user.name.clone().unwrap_or_else(|| user.login.clone())))
                            .child(div().text_size(px(12.5)).text_color(t.text3).child(format!("@{} · {} public repositories · {} followers", user.login, user.public_repos, user.followers))),
                    ),
            )
            .child(div().text_size(px(12.)).text_color(t.text3).child(if demo::enabled() {
                "Demo mode: nothing is read from GitHub."
            } else {
                "Your token is kept only in this computer's keychain. Signing out removes it and the cached data."
            }))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child({
                        let url = user.html_url.clone();
                        button("profile", "Open profile ↗", Kind::Secondary, !url.is_empty(), t).on_click(move |_, _, _| open_url(&url))
                    })
                    .child(button("signout", "Sign out", Kind::Danger, true, t).on_click(cx.listener(|app, _, _, cx| {
                        app.confirm = Some(Confirm::SignOut);
                        cx.notify();
                    }))),
            );

        let synced = self.synced_at.map(|x| format!("Last sync {}", stats::ago(x, now))).unwrap_or_else(|| "Not synced yet".into());
        let hits = self.http_cache.hits.load(std::sync::atomic::Ordering::Relaxed);
        let misses = self.http_cache.misses.load(std::sync::atomic::Ordering::Relaxed);
        let sync = card(t)
            .child(card_head(t, "⇅", "Repositories & sync", "what is counted, and when it is read"))
            .child(switch(t, "s-forks", "Count forks", "in the overview and maintenance pages", s.include_forks).on_click(toggle(cx, |s| s.include_forks = !s.include_forks)))
            .child(switch(t, "s-arch", "Count archived repositories", "in the overview and maintenance pages", s.include_archived).on_click(toggle(cx, |s| s.include_archived = !s.include_archived)))
            .child(switch(t, "s-owned", "Only repositories I own", "leave out organization and collaborator repositories", s.only_owned).on_click(toggle(cx, |s| s.only_owned = !s.only_owned)))
            .child(switch(t, "s-start", "Sync when the app starts", "the last sync shows at once either way", s.sync_on_start).on_click(toggle(cx, |s| s.sync_on_start = !s.sync_on_start)))
            .child(switch(t, "s-ci", "Tell me when CI fails", "a notice when a repository's newest checks turn red", s.ci_alerts).on_click(toggle(cx, |s| s.ci_alerts = !s.ci_alerts)))
            .child(div().text_size(px(12.5)).text_color(t.text2).child(format!(
                "{synced}. This session: {hits} answers from the cache (free), {misses} read fresh."
            )))
            .when_some(self.sync.errors.first().cloned(), |d, e| d.child(div().text_size(px(12.)).text_color(t.warn).child(format!("{} could not be read, e.g. {e}", self.sync.errors.len()))))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(button("sync-now", "Sync now", Kind::Primary, !self.sync.running, t).on_click(cx.listener(|app, _, _, cx| {
                        app.start_sync(false);
                        cx.notify();
                    })))
                    .child(button("refetch", "Read everything again", Kind::Secondary, !self.sync.running, t).on_click(cx.listener(|app, _, _, cx| {
                        app.start_sync(true);
                        cx.notify();
                    })))
                    .child(button("clear", "Clear cache", Kind::Ghost, true, t).on_click(cx.listener(|app, _, _, cx| {
                        app.confirm = Some(Confirm::ClearCache);
                        cx.notify();
                    }))),
            );

        let update_line: SharedString = match &self.update {
            UpdateState::None => "Not checked yet this session.".into(),
            UpdateState::Checking => "Checking…".into(),
            UpdateState::UpToDate => format!("{} is the newest version.", update::CURRENT_VERSION).into(),
            UpdateState::Available(i) => format!("Version {} is available.", i.version).into(),
            UpdateState::Downloading { .. } => "Downloading the update…".into(),
            UpdateState::Ready { .. } => "Downloaded: restart to update.".into(),
            UpdateState::Failed { error, .. } => format!("The check failed: {error}").into(),
        };
        let updates = card(t)
            .child(card_head(t, "↑", "Updates", "new releases from GitHub, verified by SHA-256"))
            .child(switch(t, "s-upd", "Check for updates automatically", "at start and every 3 hours", s.auto_check_updates).on_click(toggle(cx, |s| s.auto_check_updates = !s.auto_check_updates)))
            .child(div().text_size(px(12.5)).text_color(t.text2).child(update_line))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(button("check-upd", "Check now", Kind::Secondary, !matches!(self.update, UpdateState::Checking | UpdateState::Downloading { .. }), t).on_click(
                        cx.listener(|app, _, _, cx| {
                            app.check_updates(true);
                            cx.notify();
                        }),
                    ))
                    .when(self.update.info().is_some(), |d| {
                        d.child(button("show-upd", "Show update", Kind::Primary, true, t).on_click(cx.listener(|app, _, _, cx| {
                            app.show_update_dialog = true;
                            cx.notify();
                        })))
                    }),
            );

        let where_ = install::installed_root()
            .map(|r| format!("Installed in {}", r.display()))
            .unwrap_or_else(|| if install::portable() { "Running portable: data stays next to the program.".into() } else { "Not installed: running from this folder.".into() });
        let data = install::data_root();
        let install_card = card(t)
            .child(card_head(t, "▤", "Install", "where the app and its data live"))
            .child(div().text_size(px(12.5)).text_color(t.text2).child(where_))
            .child(div().text_size(px(12.5)).text_color(t.text3).child(format!("Data: {}", data.display())))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(button("open-data", "Open data folder", Kind::Secondary, true, t).on_click(move |_, _, _| {
                        let _ = open::that_detached(&data);
                    }))
                    .when(install::running_installed(), |d| {
                        d.child(button("uninstall", "Uninstall…", Kind::Danger, true, t).on_click(cx.listener(|app, _, _, cx| {
                            app.confirm = Some(Confirm::Uninstall { delete_data: false });
                            cx.notify();
                        })))
                    }),
            );

        let shortcuts = [
            ("Ctrl+1 … 4", "Overview, Repositories, Maintenance, Settings"),
            ("Ctrl+F / Ctrl+K", "search repositories"),
            ("↑ ↓  Enter", "move through the list, open"),
            ("O", "open the repository on GitHub"),
            ("F5 / Ctrl+R", "sync (with Shift: read everything again)"),
            ("Esc, Backspace, Alt+←", "back"),
        ];
        let about = card(t)
            .child(card_head(t, "ℹ", "About", "version, source and keyboard shortcuts"))
            .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child("Akulav Tracker"))
            .child(div().text_size(px(12.5)).text_color(t.text2).child(format!("Version {} · Made with ♥ by {}", update::CURRENT_VERSION, update::AUTHOR)))
            .child(div().text_size(px(12.)).text_color(t.text3).child("No telemetry. Talks only to GitHub; unchanged data is answered from GitHub's cache (ETags), which doesn't count against your limit."))
            .children(shortcuts.iter().map(|(k, v)| {
                div()
                    .flex()
                    .gap(px(10.))
                    .text_size(px(12.5))
                    .child(div().w(px(150.)).font_family(super::theme::MONO).text_color(t.text).child(k.to_string()))
                    .child(div().text_color(t.text3).child(v.to_string()))
            }))
            .child(button("source", "Source on GitHub ↗", Kind::Ghost, true, t).on_click(|_, _, _| open_url(update::REPO_URL)));

        let content = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(page_header(t, "Settings", "Settings", None))
            .child(row2(account, updates))
            .child(row2(sync, about))
            .child(install_card);
        page(self, "settings", content)
    }
}
