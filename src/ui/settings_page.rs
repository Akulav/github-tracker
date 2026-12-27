//! Settings: account, sync, updates, alerts, install and about.

use chrono::Utc;
use gpui::{div, img, prelude::*, px, AnyElement, Context, Div, FontWeight, SharedString, Window};

use super::app::{App, Confirm, UpdateState};
use super::charts::{plural, plural_of};
use super::icons::Icon;
use super::overview::page;
use super::theme::Theme;
use super::widgets::{button, button_with, kbd, muted, open_url, page_bar, panel, Kind};
use crate::backend::settings::Settings;
use crate::backend::{demo, install, stats, update};

/// A switch row: label, note, and its state; clicking flips `get`/`set` on the settings.
fn switch(t: Theme, id: &'static str, label: &str, note: &str, on: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .cursor_pointer()
        .child(div().flex().flex_col().flex_1().child(label.to_string()).child(muted(t, note.to_string())))
        .child(
            div()
                .w(px(30.))
                .h(px(18.))
                .px(px(2.))
                .flex_none()
                .rounded(px(9.))
                .flex()
                .items_center()
                .when(on, |d| d.bg(t.accent).justify_end())
                .when(!on, |d| d.bg(t.surface3))
                .child(div().size(px(14.)).rounded(px(7.)).bg(gpui::rgb(0xffffff))),
        )
}

fn section() -> Div {
    div().flex().flex_col().gap(px(12.))
}

fn buttons() -> Div {
    div().flex().gap(px(8.))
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

        let account = section()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(match avatar {
                        Some(a) => img(a).size(px(36.)).rounded(px(18.)).into_any_element(),
                        None => div().size(px(36.)).rounded(px(18.)).bg(t.surface3).into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(user.name.clone().unwrap_or_else(|| user.login.clone())))
                            .child(div().text_size(px(12.5)).text_color(t.text3).child(format!(
                                "@{} · {} · {}",
                                user.login,
                                plural_of(user.public_repos, "public repository", "public repositories"),
                                plural(user.followers, "follower")
                            ))),
                    ),
            )
            .child(div().text_size(px(12.)).text_color(t.text3).child(if demo::enabled() {
                "Demo mode: nothing is read from GitHub."
            } else {
                "Your token is kept only in this computer's keychain. Signing out removes it and the cached data."
            }))
            .child(
                buttons()
                    .child({
                        let url = user.html_url.clone();
                        button_with("profile", Some(Icon::External), "Open profile", Kind::Secondary, !url.is_empty(), t).on_click(move |_, _, _| open_url(&url))
                    })
                    .child(button("signout", "Sign out", Kind::Danger, true, t).on_click(cx.listener(|app, _, _, cx| {
                        app.confirm = Some(Confirm::SignOut);
                        cx.notify();
                    }))),
            );

        let synced = self.synced_at.map(|x| format!("Last sync {}", stats::ago(x, now))).unwrap_or_else(|| "Not synced yet".into());
        let hits = self.http_cache.hits.load(std::sync::atomic::Ordering::Relaxed);
        let misses = self.http_cache.misses.load(std::sync::atomic::Ordering::Relaxed);
        let sync = section()
            .child(switch(t, "s-forks", "Count forks", "on the Overview and Maintenance pages", s.include_forks).on_click(toggle(cx, |s| s.include_forks = !s.include_forks)))
            .child(switch(t, "s-arch", "Count archived repositories", "on the Overview and Maintenance pages", s.include_archived).on_click(toggle(cx, |s| s.include_archived = !s.include_archived)))
            .child(switch(t, "s-owned", "Only repositories I own", "leave out organization and collaborator repositories", s.only_owned).on_click(toggle(cx, |s| s.only_owned = !s.only_owned)))
            .child(switch(t, "s-start", "Sync when the app starts", "the last sync shows at once either way", s.sync_on_start).on_click(toggle(cx, |s| s.sync_on_start = !s.sync_on_start)))
            .child(switch(t, "s-ci", "Tell me when CI fails", "a notice when a repository's newest checks turn red", s.ci_alerts).on_click(toggle(cx, |s| s.ci_alerts = !s.ci_alerts)))
            .child(div().text_size(px(12.5)).text_color(t.text2).child(format!(
                "{synced}. This session: {hits} answers from the cache (free), {misses} read fresh."
            )))
            .when_some(self.sync.errors.first().cloned(), |d, e| d.child(div().text_size(px(12.)).text_color(t.warn).child(format!("{} could not be read, e.g. {e}", self.sync.errors.len()))))
            .child(
                buttons()
                    .child(button_with("sync-now", Some(Icon::Sync), "Sync now", Kind::Primary, !self.sync.running, t).on_click(cx.listener(|app, _, _, cx| {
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
            UpdateState::Failed { info: Some(_), error } => format!("The update failed: {error}").into(),
            UpdateState::Failed { info: None, error } => format!("The check failed: {error}").into(),
        };
        let updates = section()
            .child(switch(t, "s-upd", "Check for updates automatically", "at start and every 3 hours", s.auto_check_updates).on_click(toggle(cx, |s| s.auto_check_updates = !s.auto_check_updates)))
            .child(div().text_size(px(12.5)).text_color(t.text2).child(update_line))
            .child(
                buttons()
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
        let install_card = section()
            .child(div().text_size(px(12.5)).text_color(t.text2).child(where_))
            .child(div().text_size(px(12.5)).text_color(t.text3).child(format!("Data: {}", data.display())))
            .child(
                buttons()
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

        let shortcuts: [(&[&str], &str); 11] = [
            (&["Ctrl K"], "Jump to a repository or run a command"),
            (&["Ctrl 1", "2", "3", "4"], "Overview, Repositories, Maintenance, Settings"),
            (&["Ctrl F", "/"], "Filter the repository list"),
            (&["↑", "↓", "J", "K"], "Move through the list"),
            (&["Enter"], "Open the selected repository"),
            (&["O"], "Open it on GitHub"),
            (&["C"], "Copy its clone URL, on its page"),
            (&["F5", "Ctrl R"], "Sync"),
            (&["Shift F5"], "Read everything again"),
            (&["Esc", "Backspace", "Alt ←"], "Back"),
            (&["Ctrl ,"], "Settings"),
        ];
        let keys = section().gap(px(6.)).children(shortcuts.iter().map(|(keys, what)| {
            div()
                .flex()
                .items_center()
                .text_size(px(12.5))
                .child(div().w(px(170.)).flex_none().flex().gap(px(4.)).children(keys.iter().map(|k| kbd(t, k.to_string()))))
                .child(div().text_color(t.text2).child(what.to_string()))
        }));
        let about = section()
            .child(div().child(format!("Akulav Tracker {} · made by {}", update::CURRENT_VERSION, update::AUTHOR)))
            .child(muted(
                t,
                "No telemetry. Talks only to GitHub; unchanged data is answered with ETags, which don't count against your limit.",
            ))
            .child(buttons().child(button_with("source", Some(Icon::External), "Source on GitHub", Kind::Secondary, true, t).on_click(|_, _, _| open_url(update::REPO_URL))));

        // (one column, as wide as the longest line needs)
        let col = |d: Div| d.max_w(px(760.)).flex_none();
        let content = div()
            .child(col(panel(t, "Account", "", account)))
            .child(col(panel(t, "Repositories and sync", "what is counted, and when it is read", sync)))
            .child(col(panel(t, "Updates", "from GitHub releases, checked by SHA-256", updates)))
            .child(col(panel(t, "Install", "where the app and its data live", install_card)))
            .child(col(panel(t, "Keyboard", "", keys)))
            .child(col(panel(t, "About", "", about)));
        page(self, "settings", page_bar(t, "Settings", ""), content)
    }
}
