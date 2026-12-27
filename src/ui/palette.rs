//! The command palette (Ctrl+K): type a few letters to jump to a repository or run a command.

use gpui::{div, prelude::*, px, uniform_list, AnyElement, Context, FontWeight, Keystroke, ScrollStrategy, UniformListScrollHandle, Window};

use super::app::{App, Confirm, Filter, Page};
use super::icons::{icon, Icon};
use super::theme::Theme;
use super::widgets::{dot, kbd, open_url, Edit, OneLine};

const ROW_H: f32 = 32.;
const ROWS_SHOWN: usize = 10;
const MAX_ROWS: usize = 60;

pub struct Palette {
    selected: usize,
    scroll: UniformListScrollHandle,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Go(Page),
    Filter(Filter),
    Search,
    Sync { force: bool },
    OpenOnGitHub(u64),
    CopyClone(u64),
    CheckUpdates,
    Profile,
    SignOut,
}

struct Item {
    action: Action,
    icon: Icon,
    /// A repository's freshness, shown in place of the icon.
    dot: Option<gpui::Rgba>,
    title: String,
    note: String,
    keys: &'static str,
}

/// How well `query` matches `text` (higher is better), or `None`. Every word of the query must match:
/// at the start, at the start of a word, anywhere, or as letters in order ("gt" finds github-tracker).
pub fn score(query: &str, text: &str) -> Option<i32> {
    let text = text.to_lowercase();
    query.to_lowercase().split_whitespace().map(|w| word_score(w, &text)).sum()
}

fn word_score(w: &str, text: &str) -> Option<i32> {
    let boundary = |i: usize| text[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
    if text.starts_with(w) {
        return Some(100 - (text.len() - w.len()).min(20) as i32);
    }
    if let Some((i, _)) = text.match_indices(w).find(|(i, _)| boundary(*i)) {
        return Some(75 - i.min(20) as i32);
    }
    if let Some(i) = text.find(w) {
        return Some(50 - i.min(20) as i32);
    }
    // Letters in order, the first one starting a word.
    let mut letters = w.chars();
    let first = letters.next()?;
    let in_order = |rest: &str| {
        let mut rest = rest.chars();
        letters.clone().all(|l| rest.any(|c| c == l))
    };
    text.match_indices(first).any(|(i, m)| boundary(i) && in_order(&text[i + m.len()..])).then_some(10)
}

impl App {
    pub fn open_palette(&mut self, window: &mut Window) {
        if self.session().is_none() {
            return;
        }
        self.palette_field.clear();
        self.palette = Some(Palette { selected: 0, scroll: UniformListScrollHandle::new() });
        window.focus(&self.palette_field.focus);
    }

    fn close_palette(&mut self, window: &mut Window) {
        self.palette = None;
        window.focus(&self.root_focus);
    }

    fn palette_items(&mut self, t: Theme) -> Vec<Item> {
        let q = self.palette_field.text().trim().to_string();
        let mut commands: Vec<Item> = Vec::new();
        let mut add = |action, icon, title: &str, note: String, keys| commands.push(Item { action, icon, dot: None, title: title.into(), note, keys });
        if let Page::Repo(id) = self.page {
            if let Some(name) = self.repo(id).map(|r| r.name.clone()) {
                add(Action::OpenOnGitHub(id), Icon::External, "Open on GitHub", name.clone(), "O");
                add(Action::CopyClone(id), Icon::Copy, "Copy clone URL", name, "C");
            }
        }
        add(Action::Go(Page::Overview), Icon::Overview, "Go to Overview", String::new(), "Ctrl 1");
        add(Action::Go(Page::Repos), Icon::Repo, "Go to Repositories", String::new(), "Ctrl 2");
        add(Action::Go(Page::Maintenance), Icon::Pulse, "Go to Maintenance", String::new(), "Ctrl 3");
        add(Action::Go(Page::Settings), Icon::Settings, "Go to Settings", String::new(), "Ctrl 4");
        add(Action::Sync { force: false }, Icon::Sync, "Sync now", String::new(), "F5");
        let d = self.derived();
        if !q.is_empty() {
            add(Action::Sync { force: true }, Icon::Sync, "Read everything again", "sync without the cache".into(), "Shift F5");
            add(Action::Search, Icon::Search, "Filter the repository list", String::new(), "Ctrl F");
            add(Action::Filter(Filter::FailingCi), Icon::Cross, "Show failing CI", d.failing.to_string(), "");
            add(Action::Filter(Filter::Attention), Icon::Warning, "Show what needs attention", String::new(), "");
            add(Action::Filter(Filter::Private), Icon::Lock, "Show private repositories", String::new(), "");
            add(Action::Filter(Filter::Forks), Icon::Fork, "Show forks", String::new(), "");
            add(Action::Filter(Filter::Archived), Icon::Archive, "Show archived repositories", String::new(), "");
            add(Action::CheckUpdates, Icon::Download, "Check for updates", String::new(), "");
            add(Action::Profile, Icon::User, "Open my GitHub profile", String::new(), "");
            add(Action::SignOut, Icon::SignOut, "Sign out", String::new(), "");
        }
        let repos = d.all.iter().map(|r| Item {
            action: Action::Go(Page::Repo(r.id)),
            icon: Icon::Repo,
            dot: Some(t.freshness(r.fresh)),
            title: if r.owned { r.name.clone() } else { r.full_name.clone() },
            note: r.description.clone().unwrap_or_default(),
            keys: "",
        });
        if q.is_empty() {
            return commands.into_iter().chain(repos).take(MAX_ROWS).collect();
        }
        let mut hits: Vec<(i32, Item)> = repos.chain(commands).filter_map(|i| score(&q, &i.title).map(|s| (s, i))).collect();
        // (stable: equal scores keep the most recent repository first)
        hits.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
        hits.into_iter().map(|(_, i)| i).take(MAX_ROWS).collect()
    }

    pub fn palette_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let cmd = k.modifiers.control || k.modifiers.platform;
        let count = self.palette_items(Theme::for_appearance(window.appearance())).len();
        let Some(p) = &mut self.palette else { return };
        let last = count.saturating_sub(1);
        let to = match k.key.as_str() {
            "escape" => {
                self.close_palette(window);
                return cx.notify();
            }
            "k" | "p" if cmd => {
                self.close_palette(window);
                return cx.notify();
            }
            "enter" => {
                let i = p.selected;
                return self.run_palette(i, window, cx);
            }
            "down" => (p.selected + 1) % count.max(1),
            "up" => p.selected.checked_sub(1).unwrap_or(last),
            "pagedown" => (p.selected + ROWS_SHOWN).min(last),
            "pageup" => p.selected.saturating_sub(ROWS_SHOWN),
            _ => match self.palette_field.key(k, cx) {
                Edit::Ignored => return,
                Edit::Moved => return cx.notify(),
                Edit::Changed => 0,
            },
        };
        p.selected = to;
        p.scroll.scroll_to_item(to, ScrollStrategy::Center);
        cx.notify();
    }

    fn run_palette(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let action = self.palette_items(Theme::for_appearance(window.appearance())).get(i).map(|i| i.action);
        let Some(action) = action else { return };
        self.close_palette(window);
        match action {
            Action::Go(p) => self.go(p),
            Action::Filter(f) => self.show_filter(f),
            Action::Search => self.focus_search(window),
            Action::Sync { force } => self.start_sync(force),
            Action::OpenOnGitHub(id) => {
                if let Some(r) = self.repo(id) {
                    open_url(&r.html_url);
                }
            }
            Action::CopyClone(id) => self.copy_clone_url(id, cx),
            Action::CheckUpdates => {
                self.go(Page::Settings);
                self.check_updates(true);
            }
            Action::Profile => {
                if let Some(s) = self.session() {
                    open_url(&s.user.html_url);
                }
            }
            Action::SignOut => self.confirm = Some(Confirm::SignOut),
        }
        cx.notify();
    }

    pub fn palette_overlay(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.palette.as_ref()?;
        let items = std::rc::Rc::new(self.palette_items(t));
        let count = items.len();
        let p = self.palette.as_mut()?;
        p.selected = p.selected.min(count.saturating_sub(1));
        let (selected, scroll) = (p.selected, p.scroll.clone());

        let input = div()
            .track_focus(&self.palette_field.focus)
            .h(px(44.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(t.line)
            .text_size(px(14.))
            .child(icon(Icon::Search, 16., t.text3))
            .child(self.palette_field.render_text(t, window))
            .child(kbd(t, "Esc"));
        let list = if count == 0 {
            div().py(px(28.)).text_center().text_color(t.text3).child("Nothing matches").into_any_element()
        } else {
            let rows = items.clone();
            uniform_list(
                "palette-list",
                count,
                cx.processor(move |_app, range: std::ops::Range<usize>, _window, cx| range.map(|i| palette_row(t, &rows[i], i, i == selected, cx)).collect::<Vec<_>>()),
            )
            .track_scroll(scroll)
            .h(px(count.min(ROWS_SHOWN) as f32 * ROW_H))
            .into_any_element()
        };
        let hint = |key: &'static str, what: &'static str| div().flex().items_center().gap(px(5.)).child(kbd(t, key)).child(what);
        let footer = div()
            .h(px(28.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(14.))
            .border_t_1()
            .border_color(t.line)
            .text_size(px(11.))
            .text_color(t.text3)
            .child(hint("↑ ↓", "move"))
            .child(hint("Enter", "open"));
        let panel = div()
            .id("palette")
            .occlude()
            .w(px(600.))
            .max_w(gpui::relative(0.9))
            .flex()
            .flex_col()
            .rounded(px(10.))
            .bg(t.surface)
            .border_1()
            .border_color(t.line2)
            .shadow_lg()
            .overflow_hidden()
            .child(input)
            .child(div().p(px(4.)).child(list))
            .child(footer);
        let scrim = if t.dark { gpui::rgba(0x00000066) } else { gpui::rgba(0x14182026) };
        Some(
            div()
                .id("palette-scrim")
                .occlude()
                .absolute()
                .inset_0()
                .bg(scrim)
                .flex()
                .justify_center()
                .items_start()
                .pt(px(88.))
                .on_click(cx.listener(|app, _, window, cx| {
                    app.close_palette(window);
                    cx.notify();
                }))
                .child(panel)
                .into_any_element(),
        )
    }
}

fn palette_row(t: Theme, item: &Item, i: usize, selected: bool, cx: &mut Context<App>) -> AnyElement {
    let hover = t.surface2;
    div()
        .id(("palette-row", i))
        .h(px(ROW_H))
        .w_full()
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(6.))
        .cursor_pointer()
        .when(selected, |d| d.bg(t.surface3))
        .when(!selected, move |d| d.hover(move |s| s.bg(hover)))
        .child(div().w(px(16.)).flex_none().flex().justify_center().child(match item.dot {
            Some(c) => dot(c, 8.).into_any_element(),
            None => icon(item.icon, 15., t.text2).into_any_element(),
        }))
        .child(div().flex_none().max_w(px(280.)).one_line().font_weight(FontWeight::MEDIUM).child(item.title.clone()))
        .child(div().flex_1().min_w(px(0.)).one_line().text_size(px(12.)).text_color(t.text3).child(item.note.clone()))
        .when(!item.keys.is_empty(), |d| d.child(kbd(t, item.keys)))
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            app.run_palette(i, window, cx);
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        let s = |q| score(q, "github-tracker");
        assert!(s("git") > s("track") && s("track") > s("rack") && s("rack") > s("gt"), "start, word, inside, letters");
        assert!(s("gt").is_some() && s("tg").is_none() && s("zzz").is_none());
        assert!(score("cli", "acme-tools/inventory-api").is_none(), "letters from the middle of a word aren't initials");
        assert!(s("git track").is_some() && s("git zzz").is_none(), "every word must match");
        assert!(score("Éc", "école").is_some());
        assert!(score("sync", "Sync now") > score("sync", "Read and sync"));
    }
}
