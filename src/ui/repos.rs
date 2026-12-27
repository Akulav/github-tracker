//! Repositories: one line each, in sortable columns. ↑/↓ or J/K to move, Enter to open, O for GitHub,
//! Ctrl+F or / to filter.

use std::borrow::Borrow;
use std::cmp::Ordering;

use chrono::Utc;
use gpui::{div, prelude::*, px, uniform_list, AnyElement, Context, FontWeight, Window};

use super::app::{App, Filter};
use super::charts;
use super::derive::RepoInfo;
use super::icons::{icon, Icon};
use super::theme::{language_color, Theme};
use super::widgets::{bar, button, dot, empty_state, open_url, page_bar, spacer, tip, Kind, OneLine};
use crate::backend::github::CiState;
use crate::backend::settings::SortKey;
use crate::backend::stats;

pub fn matches_filter(r: &RepoInfo, f: Filter) -> bool {
    match f {
        Filter::All => true,
        Filter::Owned => r.owned,
        Filter::Private => r.private,
        Filter::Public => !r.private,
        Filter::Forks => r.fork,
        Filter::Archived => r.archived,
        Filter::Attention => r.needs_attention(),
        Filter::FailingCi => r.failing(),
    }
}

/// Every word must be in the name, the description or a topic, or start the language's name.
pub fn matches_search(r: &RepoInfo, q: &str) -> bool {
    let q = q.to_lowercase();
    q.split_whitespace().all(|w| {
        r.full_name.to_lowercase().contains(w)
            || r.description.as_deref().is_some_and(|d| d.to_lowercase().contains(w))
            || r.topics.iter().any(|t| t.contains(w))
            || r.language.as_deref().is_some_and(|l| l.to_lowercase().starts_with(w))
    })
}

/// Sort by `key`; equal ones go by name, A to Z either way.
pub fn sort<R: Borrow<RepoInfo>>(list: &mut [R], key: SortKey, desc: bool) {
    let name = |r: &RepoInfo| r.name.to_lowercase();
    list.sort_by(|a, b| {
        let (a, b): (&RepoInfo, &RepoInfo) = (a.borrow(), b.borrow());
        let o: Ordering = match key {
            SortKey::LastCommit => a.last.cmp(&b.last),
            SortKey::Name => name(a).cmp(&name(b)),
            SortKey::Commits => a.commits.cmp(&b.commits),
            SortKey::Lines => a.lines.map(|l| l.0).cmp(&b.lines.map(|l| l.0)),
            SortKey::Stars => a.stars.cmp(&b.stars),
        };
        let o = if desc { o.reverse() } else { o };
        o.then_with(|| name(a).cmp(&name(b)))
    });
}

const ROW_H: f32 = 32.0;

/// Column widths shared by the header and every row, so the numbers line up.
const COL_LANG: f32 = 98.;
const COL_SPARK: f32 = 78.;
const COL_COMMITS: f32 = 66.;
const COL_LINES: f32 = 78.;
const COL_LAST: f32 = 88.;
const COL_STARS: f32 = 50.;
const COL_ISSUES: f32 = 50.;
const COL_OPEN: f32 = 22.;
/// Under this window width the 26 weeks' bars give their room to the names.
const SPARK_FROM: f32 = 1120.;
const ROW_GAP: f32 = 10.;
const ROW_PAD: f32 = 10.;
/// The list's own side padding (its rows are rounded).
const LIST_PAD: f32 = 6.;

/// A right-aligned figure in a fixed-width column.
fn num(t: Theme, w: f32, value: String) -> gpui::Div {
    div().w(px(w)).flex_none().text_right().whitespace_nowrap().text_size(px(12.5)).text_color(if value == "—" { t.text3 } else { t.text2 }).child(value)
}

impl App {
    fn sort_by(&mut self, k: SortKey) {
        if self.settings.sort == k {
            self.settings.sort_desc = !self.settings.sort_desc;
        } else {
            self.settings.sort = k;
            self.settings.sort_desc = k != SortKey::Name;
        }
        self.mark_dirty();
        self.select_row(0);
    }

    /// The column names; the ones that sort are buttons.
    fn column_header(&self, t: Theme, spark: bool, cx: &mut Context<Self>) -> gpui::Div {
        let (sorted, desc) = (self.settings.sort, self.settings.sort_desc);
        let hover = t.text;
        let col = |w: Option<f32>, label: &'static str, key: Option<SortKey>, right: bool| {
            let on = key.is_some() && key == Some(sorted);
            let d = div()
                .id(label)
                .h_full()
                .flex()
                .items_center()
                .gap(px(2.))
                .whitespace_nowrap()
                .text_color(if on { t.text } else { t.text3 })
                .when(right, |d| d.justify_end())
                .child(label)
                .when(on, |d| d.child(icon(if desc { Icon::Down } else { Icon::Up }, 12., t.text)));
            let d = match w {
                Some(w) => d.w(px(w)).flex_none(),
                None => d.flex_1().min_w(px(0.)),
            };
            match key {
                Some(k) => d
                    .cursor_pointer()
                    .hover(move |s| s.text_color(hover))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.sort_by(k);
                        cx.notify();
                    }))
                    .into_any_element(),
                None => d.into_any_element(),
            }
        };
        div()
            .h(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PAD + LIST_PAD))
            .border_b_1()
            .border_color(t.line)
            .text_size(px(11.5))
            .child(div().w(px(8.)).flex_none())
            .child(col(None, "Name", Some(SortKey::Name), false))
            .child(col(Some(COL_LANG), "Language", None, false))
            .when(spark, |d| d.child(col(Some(COL_SPARK), "26 weeks", None, false)))
            .child(col(Some(COL_COMMITS), "Commits", Some(SortKey::Commits), true))
            .child(col(Some(COL_LINES), "Lines", Some(SortKey::Lines), true))
            .child(col(Some(COL_LAST), "Last commit", Some(SortKey::LastCommit), true))
            .child(col(Some(COL_STARS), "Stars", Some(SortKey::Stars), true))
            .child(col(Some(COL_ISSUES), "Issues", None, true))
            .child(div().w(px(COL_OPEN)).flex_none())
    }

    pub fn repos_page(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Utc::now();
        let d = self.derived();
        let shown = self.visible_repos();
        self.list.selected = self.list.selected.min(shown.len().saturating_sub(1));
        let selected = self.list.selected;
        let spark = window.viewport_size().width >= px(SPARK_FROM);

        let count = if shown.len() == d.all.len() { shown.len().to_string() } else { format!("{} of {}", shown.len(), d.all.len()) };
        let top = page_bar(t, "Repositories", count).child(spacer()).child(self.search.render("search", Some(Icon::Search), t, window).w(px(320.)));

        let mut tabs = bar(t).h(px(36.)).gap(px(2.)).px(px(10.));
        for (i, f) in Filter::ALL.into_iter().enumerate() {
            let n = d.all.iter().filter(|r| matches_filter(r, f)).count();
            let on = self.list.filter == f;
            if n == 0 && f != Filter::All && !on {
                continue;
            }
            let (on_bg, hover) = (t.surface3, t.surface2);
            tabs = tabs.child(
                div()
                    .id(("tab", i))
                    .h(px(24.))
                    .px(px(8.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(on, |d| d.bg(on_bg).text_color(t.text))
                    .when(!on, move |d| d.text_color(t.text2).hover(move |s| s.bg(hover)))
                    .child(f.label())
                    .child(div().text_size(px(11.)).text_color(if f == Filter::FailingCi { t.bad } else { t.text3 }).child(n.to_string()))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.show_filter(f);
                        cx.notify();
                    })),
            );
        }

        let list = if d.all.is_empty() {
            let body = if self.sync.running { "They appear here as GitHub answers." } else { "Press F5 to sync." };
            empty_state(t, if self.sync.running { "Fetching your repositories" } else { "No repositories yet" }, body).into_any_element()
        } else if shown.is_empty() {
            empty_state(t, "Nothing matches", "Try another word, or look in every repository.")
                .child(div().pt(px(10.)).child(button("clear-filters", "Clear filters", Kind::Secondary, true, t).on_click(cx.listener(|app, _, _, cx| {
                    app.search.clear();
                    app.show_filter(Filter::All);
                    cx.notify();
                }))))
                .into_any_element()
        } else {
            uniform_list(
                "repo-list",
                shown.len(),
                cx.processor(move |_app, range: std::ops::Range<usize>, _window, cx| {
                    range.map(|i| repo_row(t, &shown[i], (i == selected, spark), now, i, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(self.list.scroll.clone())
            .flex_1()
            .px(px(LIST_PAD))
            .py(px(4.))
            .into_any_element()
        };
        let header = (!d.all.is_empty()).then(|| self.column_header(t, spark, cx));
        div().size_full().flex().flex_col().child(top).child(tabs).children(header).child(list).into_any_element()
    }
}

fn repo_row(t: Theme, r: &RepoInfo, (selected, spark): (bool, bool), now: chrono::DateTime<Utc>, i: usize, cx: &mut Context<App>) -> AnyElement {
    let id = r.id;
    let url = r.html_url.clone();
    let (hover, hover2) = (t.surface2, t.surface3);
    let mut marks = div().flex().flex_none().items_center().gap(px(5.));
    for (on, ic) in [(r.private, Icon::Lock), (r.fork, Icon::Fork), (r.archived, Icon::Archive)] {
        if on {
            marks = marks.child(icon(ic, 12., t.text3));
        }
    }
    if let Some(ci) = r.ci {
        marks = marks.child(icon(ci_icon(ci), 13., t.ci(ci)));
    }
    let last = match (r.last, r.days) {
        (Some(l), Some(0)) => stats::ago(l, now).replace(" minutes", "m").replace(" minute", "m").replace(" hours", "h").replace(" hour", "h"),
        (_, Some(d)) => format!("{} ago", stats::short_age(d)),
        _ => "—".into(),
    };
    let lines = r.lines.map(|(n, exact)| if exact { stats::grouped(n) } else { format!("≈{}", stats::grouped(n)) });
    div()
        .id(("repo", i))
        .w_full()
        .h(px(ROW_H))
        .px(px(ROW_PAD))
        .flex()
        .items_center()
        .gap(px(ROW_GAP))
        .rounded(px(6.))
        .when(selected, |d| d.bg(t.surface3))
        .when(!selected, move |d| d.hover(move |s| s.bg(hover)))
        .cursor_pointer()
        .child(dot(t.freshness(r.fresh), 8.))
        .child(
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w(px(0.))
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .max_w(gpui::relative(0.75))
                        .min_w(px(0.))
                        .whitespace_nowrap()
                        .when(!r.owned, |d| d.child(div().flex_none().text_color(t.text3).child(format!("{}/", r.owner))))
                        .child(div().min_w(px(0.)).one_line().font_weight(FontWeight::MEDIUM).child(r.name.clone())),
                )
                .child(marks)
                .child(div().flex_1().min_w(px(0.)).one_line().text_size(px(12.)).text_color(t.text3).child(r.description.clone().unwrap_or_default())),
        )
        .child(
            div()
                .w(px(COL_LANG))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(t.text2)
                .when_some(r.language.clone(), |d, l| d.child(dot(language_color(&l), 7.)).child(div().min_w(px(0.)).one_line().child(l))),
        )
        .when(spark, |d| d.child(div().w(px(COL_SPARK)).flex_none().child(charts::sparkline(t, &r.recent_weeks, COL_SPARK, 16., t.accent))))
        .child(num(t, COL_COMMITS, r.commits.map(stats::grouped).unwrap_or_else(|| "—".into())))
        .child(num(t, COL_LINES, lines.unwrap_or_else(|| "—".into())))
        .child(num(t, COL_LAST, last))
        .child(num(t, COL_STARS, if r.stars == 0 { "—".into() } else { stats::compact(r.stars) }))
        .child(num(t, COL_ISSUES, if r.open_issues == 0 { "—".into() } else { stats::compact(r.open_issues) }))
        .child(
            div()
                .id(("gh", i))
                .size(px(COL_OPEN))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .hover(move |s| s.bg(hover2))
                .child(icon(Icon::External, 13., t.text3))
                .tooltip(tip(vec!["Open on GitHub".into(), "O".into()], t.dark))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    open_url(&url);
                }),
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            app.list.selected = i;
            app.open_repo(id);
            cx.notify();
        }))
        .into_any_element()
}

pub fn ci_icon(c: CiState) -> Icon {
    match c {
        CiState::Passing => Icon::Check,
        CiState::Failing => Icon::Cross,
        CiState::Running => Icon::Clock,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::stats::Freshness;

    fn info(name: &str, stars: u64, days: Option<i64>) -> RepoInfo {
        let last = days.map(|d| Utc::now() - chrono::Duration::days(d));
        RepoInfo {
            id: stars,
            name: name.into(),
            full_name: format!("me/{name}"),
            owner: "me".into(),
            owned: true,
            description: Some("A thing in Rust".into()),
            language: Some("Rust".into()),
            topics: vec!["desktop".into()],
            private: false,
            fork: false,
            archived: false,
            stars,
            open_issues: 0,
            last,
            days,
            fresh: Freshness::from_days(days),
            commits: Some(stars * 10),
            lines: None,
            recent_weeks: vec![],
            commits_4w: 0,
            attention: 0,
            ci: None,
            html_url: String::new(),
        }
    }

    #[test]
    fn search_and_filters() {
        let mut r = info("tracker", 1, Some(400));
        assert!(matches_search(&r, "track"));
        assert!(matches_search(&r, "me/ thing"));
        assert!(matches_search(&r, "rust"));
        assert!(matches_search(&r, "ru desk"), "a language's first letters, a topic");
        assert!(!matches_search(&r, "python"));
        assert!(matches_filter(&r, Filter::Attention));
        assert!(!matches_filter(&r, Filter::Forks));
        assert!(!matches_filter(&r, Filter::FailingCi));
        r.ci = Some(CiState::Failing);
        assert!(matches_filter(&r, Filter::FailingCi));
        r.archived = true;
        assert!(!matches_filter(&r, Filter::FailingCi), "archived repositories don't alert");
    }

    #[test]
    fn sorting() {
        let mut v = vec![info("b", 5, Some(10)), info("a", 9, Some(1)), info("c", 1, None)];
        sort(&mut v, SortKey::Stars, true);
        assert_eq!(v.iter().map(|r| r.name.as_str()).collect::<String>(), "abc");
        sort(&mut v, SortKey::Name, false);
        assert_eq!(v.iter().map(|r| r.name.as_str()).collect::<String>(), "abc");
        sort(&mut v, SortKey::LastCommit, true);
        assert_eq!(v.iter().map(|r| r.name.as_str()).collect::<String>(), "abc", "most recent first, never-committed last");
        let mut ties = vec![info("b", 2, None), info("a", 2, None), info("c", 3, None)];
        sort(&mut ties, SortKey::Stars, true);
        assert_eq!(ties.iter().map(|r| r.name.as_str()).collect::<String>(), "cab", "ties stay A to Z when descending");
    }
}
