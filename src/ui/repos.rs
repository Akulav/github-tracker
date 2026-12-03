//! Repositories: searchable, filterable, sortable list. ↑/↓ to move, Enter to open, Ctrl+F to search.

use chrono::Utc;
use gpui::{div, prelude::*, px, uniform_list, AnyElement, Context, FontWeight, Window};

use super::app::{App, Filter};
use super::charts;
use super::derive::RepoInfo;
use super::theme::{language_color, Theme};
use super::widgets::{chip, dot, empty_state, open_url, page_header, tip};
use crate::backend::github::CiState;
use crate::backend::settings::SortKey;
use crate::backend::stats::{self, Freshness};

pub fn matches_filter(r: &RepoInfo, f: Filter) -> bool {
    match f {
        Filter::All => true,
        Filter::Owned => r.owned,
        Filter::Private => r.private,
        Filter::Public => !r.private,
        Filter::Forks => r.fork,
        Filter::Archived => r.archived,
        Filter::Attention => !r.archived && matches!(r.fresh, Freshness::Stale | Freshness::Dormant),
        Filter::FailingCi => !r.archived && r.ci == Some(CiState::Failing),
    }
}

pub fn matches_search(r: &RepoInfo, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let q = q.to_lowercase();
    q.split_whitespace().all(|w| {
        r.full_name.to_lowercase().contains(w)
            || r.description.as_deref().is_some_and(|d| d.to_lowercase().contains(w))
            || r.language.as_deref().is_some_and(|l| l.to_lowercase() == w)
    })
}

pub fn sort(list: &mut [RepoInfo], key: SortKey, desc: bool) {
    list.sort_by(|a, b| {
        let o = match key {
            SortKey::LastCommit => a.last.cmp(&b.last),
            SortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortKey::Commits => a.commits.cmp(&b.commits),
            SortKey::Lines => a.lines.map(|l| l.0).cmp(&b.lines.map(|l| l.0)),
            SortKey::Stars => a.stars.cmp(&b.stars),
        };
        let o = o.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        if desc {
            o.reverse()
        } else {
            o
        }
    });
}

const ROW_H: f32 = 64.0;

/// Column widths shared by the header and every row, so the numbers line up.
const COL_LANG: f32 = 112.;
const COL_SPARK: f32 = 104.;
const COL_NUM: f32 = 84.;
const COL_LAST: f32 = 104.;
const COL_STARS: f32 = 56.;
const COL_OPEN: f32 = 30.;
const ROW_GAP: f32 = 14.;
const ROW_PAD: f32 = 12.;

/// A right-aligned figure over its note, in a fixed-width column.
fn num_cell(t: Theme, w: f32, value: String, note: String, color: gpui::Rgba) -> gpui::Div {
    div()
        .w(px(w))
        .flex_none()
        .flex()
        .flex_col()
        .items_end()
        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(color).child(value))
        .child(div().text_size(px(11.)).text_color(t.text3).whitespace_nowrap().child(note))
}

fn column_header(t: Theme) -> gpui::Div {
    let label = |w: Option<f32>, s: &'static str, right: bool| {
        let d = div().text_size(px(11.)).text_color(t.text3).whitespace_nowrap().child(s);
        let d = if right { d.text_right() } else { d };
        match w {
            Some(w) => d.w(px(w)).flex_none(),
            None => d.flex_1().min_w(px(0.)),
        }
    };
    div()
        .flex()
        .items_center()
        .gap(px(ROW_GAP))
        .px(px(ROW_PAD + 1.))
        .pb(px(6.))
        .border_b_1()
        .border_color(t.line)
        .child(div().w(px(9.)).flex_none())
        .child(label(None, "REPOSITORY", false))
        .child(label(Some(COL_LANG), "LANGUAGE", false))
        .child(label(Some(COL_SPARK), "LAST 26 WEEKS", false))
        .child(label(Some(COL_NUM), "COMMITS", true))
        .child(label(Some(COL_NUM), "LINES", true))
        .child(label(Some(COL_LAST), "LAST COMMIT", true))
        .child(label(Some(COL_STARS), "STARS", true))
        .child(div().w(px(COL_OPEN)).flex_none())
}

impl App {
    /// The list as shown: search, filter and sort applied.
    pub fn visible_repos(&self) -> Vec<RepoInfo> {
        let now = Utc::now();
        let q = self.search.text.trim().to_string();
        let mut v: Vec<RepoInfo> =
            self.infos(self.repos.iter(), now).into_iter().filter(|r| matches_filter(r, self.list.filter) && matches_search(r, &q)).collect();
        sort(&mut v, self.settings.sort, self.settings.sort_desc);
        v
    }

    pub fn repos_page(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Utc::now();
        let all = self.infos(self.repos.iter(), now);
        let shown = self.visible_repos();
        self.list.selected = self.list.selected.min(shown.len().saturating_sub(1));
        let selected = self.list.selected;

        let mut pills = div().flex().flex_wrap().gap(px(6.));
        for (i, f) in Filter::ALL.into_iter().enumerate() {
            let n = all.iter().filter(|r| matches_filter(r, f)).count();
            if n == 0 && !matches!(f, Filter::All) && self.list.filter != f {
                continue;
            }
            let on = self.list.filter == f;
            let (bg, line, hover) = (t.accent_soft, t.line2, t.surface2);
            pills = pills.child(
                div()
                    .id(("pill", i))
                    .px(px(11.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(99.))
                    .border_1()
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .when(on, |d| d.bg(bg).border_color(t.accent).text_color(t.text))
                    .when(!on, move |d| d.border_color(line).text_color(t.text2).hover(move |s| s.bg(hover)))
                    .when(f == Filter::FailingCi && n > 0, |d| d.text_color(t.bad))
                    .child(f.label())
                    .child(div().text_color(t.text3).child(n.to_string()))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.list.filter = f;
                        app.list.selected = 0;
                        cx.notify();
                    })),
            );
        }

        let mut sorts = div().flex().items_center().gap(px(4.)).child(div().text_size(px(12.)).text_color(t.text3).mr(px(4.)).child("Sort"));
        for (i, k) in SortKey::ALL.into_iter().enumerate() {
            let on = self.settings.sort == k;
            let arrow = if on { if self.settings.sort_desc { " ↓" } else { " ↑" } } else { "" };
            let hover = t.surface2;
            sorts = sorts.child(
                div()
                    .id(("sort", i))
                    .px(px(9.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .text_color(if on { t.text } else { t.text2 })
                    .when(on, |d| d.bg(t.surface2).font_weight(FontWeight::SEMIBOLD))
                    .hover(move |s| s.bg(hover))
                    .child(format!("{}{arrow}", k.label()))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.settings.sort == k {
                            app.settings.sort_desc = !app.settings.sort_desc;
                        } else {
                            app.settings.sort = k;
                            app.settings.sort_desc = !matches!(k, SortKey::Name);
                        }
                        app.mark_dirty();
                        cx.notify();
                    })),
            );
        }

        let header = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .px(px(28.))
            .pt(px(28.))
            .pb(px(12.))
            .child(page_header(t, "Repositories", format!("{} of {}", shown.len(), all.len()), None))
            .child(self.search.render("search", t, window))
            .child(pills)
            .child(sorts);

        let list = if shown.is_empty() {
            div()
                .px(px(28.))
                .child(empty_state(
                    t,
                    if self.repos.is_empty() { "No repositories yet" } else { "Nothing matches" },
                    if self.repos.is_empty() { "Press F5 to sync." } else { "Try another search or filter (Esc clears the search box focus, Ctrl+A clears it)." },
                ))
                .into_any_element()
        } else {
            let rows = std::rc::Rc::new(shown);
            let count = rows.len();
            uniform_list(
                "repo-list",
                count,
                cx.processor(move |_app, range: std::ops::Range<usize>, _window, cx| {
                    range.map(|i| repo_row(t, &rows[i], i == selected, now, i, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(self.list.scroll.clone())
            .flex_1()
            .px(px(20.))
            .pb(px(20.))
            .into_any_element()
        };
        let columns = div().px(px(20.)).pt(px(2.)).pb(px(4.)).child(column_header(t));
        div().size_full().flex().flex_col().child(header).when(!self.repos.is_empty(), |d| d.child(columns)).child(list).into_any_element()
    }
}

fn repo_row(t: Theme, r: &RepoInfo, selected: bool, now: chrono::DateTime<Utc>, i: usize, cx: &mut Context<App>) -> AnyElement {
    let id = r.id;
    let url = r.html_url.clone();
    let hover = t.surface2;
    let mut badges = div().flex().gap(px(6.));
    if r.private {
        badges = badges.child(chip(t, "private", t.text3));
    }
    if r.fork {
        badges = badges.child(chip(t, "fork", t.text3));
    }
    if r.archived {
        badges = badges.child(chip(t, "archived", t.text3));
    }
    if let Some(ci) = r.ci {
        let label = match ci {
            CiState::Passing => "CI ✓",
            CiState::Failing => "CI ✕",
            CiState::Running => "CI …",
        };
        badges = badges.child(chip(t, label, t.ci(ci)));
    }
    let last = r.last.map(|l| stats::ago(l, now)).unwrap_or_else(|| "no commits".into());
    div()
        .id(("repo", i))
        .w_full()
        .h(px(ROW_H))
        .px(px(ROW_PAD))
        .flex()
        .items_center()
        .gap(px(ROW_GAP))
        .rounded(px(12.))
        .border_1()
        .border_color(if selected { t.accent } else { gpui::rgba(0x00000000) })
        .when(selected, |d| d.bg(t.surface))
        .hover(move |s| s.bg(hover))
        .cursor_pointer()
        .child(div().flex_none().child(dot(t.freshness(r.fresh), 9.)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(r.name.clone()))
                        .when(!r.owned, |d| d.child(div().text_size(px(12.)).text_color(t.text3).child(r.owner.clone())))
                        .child(badges),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(t.text3)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(r.description.clone().unwrap_or_default()),
                ),
        )
        .child(
            div()
                .w(px(COL_LANG))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(t.text2)
                .overflow_hidden()
                .when_some(r.language.clone(), |d, l| d.child(dot(language_color(&l), 8.)).child(div().whitespace_nowrap().overflow_hidden().text_ellipsis().child(l)))
                .when(r.language.is_none(), |d| d.text_color(t.text3).child("—")),
        )
        .child(
            div()
                .w(px(COL_SPARK))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(charts::sparkline(t, &r.recent_weeks, COL_SPARK, 20., t.accent))
                .child(div().text_size(px(11.)).text_color(t.text3).whitespace_nowrap().child(format!("{} in 4 weeks", r.commits_4w))),
        )
        .child(num_cell(t, COL_NUM, r.commits.map(stats::grouped).unwrap_or_else(|| "—".into()), String::new(), t.text))
        .child(num_cell(
            t,
            COL_NUM,
            r.lines.map(|(n, exact)| if exact { stats::grouped(n) } else { format!("≈{}", stats::grouped(n)) }).unwrap_or_else(|| "—".into()),
            if r.lines.is_some_and(|l| !l.1) { "estimated".into() } else { String::new() },
            t.text,
        ))
        .child(num_cell(
            t,
            COL_LAST,
            last,
            r.last.map(|l| l.format("%b %-d, %Y").to_string()).unwrap_or_default(),
            t.text,
        ))
        .child(num_cell(t, COL_STARS, stats::grouped(r.stars), format!("{} issues", r.open_issues), t.text2))
        .child(
            div()
                .id(("gh", i))
                .w(px(COL_OPEN))
                .flex_none()
                .flex()
                .justify_center()
                .py(px(4.))
                .py(px(4.))
                .rounded(px(8.))
                .text_color(t.text3)
                .hover(move |s| s.bg(hover))
                .child("↗")
                .tooltip(tip(vec!["Open on GitHub".into()], t.dark))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    open_url(&url);
                }),
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            app.open_repo(id);
            cx.notify();
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }
}
