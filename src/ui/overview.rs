//! Overview: totals, failing CI, activity over the year, languages, what needs attention and what's active.
//! Also the page frame and the small repository rows the other pages share.

use chrono::Utc;
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Hsla, Window};

use super::app::{App, Filter, Page};
use super::charts;
use super::derive::RepoInfo;
use super::icons::Icon;
use super::theme::{language_color, Theme};
use super::widgets::{button, button_with, dot, empty_state, list_panel, muted, page_bar, panel, spacer, stat_strip, Kind, OneLine};
use crate::backend::github::CiState;
use crate::backend::stats::{self, Freshness};

/// A page: its bar stays, the rest scrolls and keeps a readable width.
pub fn page(app: &App, id: &'static str, bar: Div, content: Div) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(bar)
        .child(
            div()
                .id(id)
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .track_scroll(&app.page_scroll)
                .child(content.w_full().max_w(px(1320.)).mx_auto().p(px(16.)).flex().flex_col().gap(px(12.))),
        )
        .into_any_element()
}

pub fn row2(a: Div, b: Div) -> Div {
    let half = |d: Div| div().flex_1().min_w(px(340.)).flex().flex_col().child(d);
    div().flex().flex_wrap().gap(px(12.)).child(half(a)).child(half(b))
}

/// One repository in a short list, on one line: name, a note, something on the right.
pub fn mini_row(t: Theme, cx: &mut Context<App>, key: (&'static str, usize), r: &RepoInfo, right: String, right_color: gpui::Rgba, sub: String) -> impl IntoElement {
    let id = r.id;
    let hover = t.surface2;
    div()
        .id(key)
        .h(px(28.))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(dot(t.freshness(r.fresh), 7.))
        .child(div().flex_none().max_w(gpui::relative(0.6)).one_line().font_weight(FontWeight::MEDIUM).child(r.name.clone()))
        .child(div().flex_1().min_w(px(0.)).one_line().text_size(px(12.)).text_color(t.text3).child(sub))
        .child(div().flex_none().text_size(px(12.)).text_color(right_color).child(right))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.open_repo(id);
            cx.notify();
        }))
}

pub fn top_languages(langs: &[(String, u64)], n: usize) -> Vec<(String, u64, Hsla)> {
    let mut out: Vec<(String, u64, Hsla)> = langs.iter().take(n).map(|(l, b)| (l.clone(), *b, language_color(l))).collect();
    let rest: u64 = langs.iter().skip(n).map(|(_, b)| b).sum();
    if rest > 0 {
        out.push(("Other".into(), rest, gpui::hsla(0., 0., 0.55, 1.)));
    }
    out
}

pub fn open_issues(n: u64) -> String {
    charts::plural(n, "open issue")
}

impl App {
    pub fn overview_page(&mut self, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Utc::now();
        let d = self.derived();
        let (totals, infos) = (&d.totals, &d.counted);
        let top = page_bar(t, "Overview", charts::plural_of(totals.repos as u64, "repository", "repositories")).child(spacer()).child(
            button_with("ov-sync", Some(Icon::Sync), "Sync", Kind::Secondary, !self.sync.running, t).on_click(cx.listener(|app, _, _, cx| {
                app.start_sync(false);
                cx.notify();
            })),
        );
        if infos.is_empty() {
            let (title, body) = if self.sync.running {
                ("Fetching your repositories", "The first sync reads every repository's statistics; it takes a moment.")
            } else {
                ("No repositories yet", "Press F5 to sync, or check what is counted in Settings.")
            };
            return page(self, "overview", top, div().child(empty_state(t, title, body)));
        }

        let lines = if totals.lines_estimated { format!("≈{}", stats::compact(totals.lines)) } else { stats::compact(totals.lines) };
        let mut content = div().child(stat_strip(
            t,
            vec![
                ("Repositories", totals.repos.to_string(), format!("{} private", totals.private), t.text),
                ("Commits", stats::compact(totals.commits), "on default branches".into(), t.text),
                ("Lines of code", lines, if totals.lines_estimated { "some estimated from size" } else { "added minus removed" }.into(), t.text),
                ("Last 30 days", stats::grouped(totals.commits_30d as u64), format!("commits · {}-day streak", totals.streak), t.text),
                ("Stars", stats::compact(totals.stars), charts::plural(totals.forks, "fork"), t.text),
            ],
        ));

        // Failing CI first: it's what most likely needs you today.
        let failing: Vec<_> = infos.iter().filter(|r| r.failing()).collect();
        if !failing.is_empty() {
            let mut rows = div().flex().flex_col();
            for (i, r) in failing.iter().take(6).enumerate() {
                let sub = r.last.map(|l| format!("last commit {}", stats::ago(l, now))).unwrap_or_default();
                rows = rows.child(mini_row(t, cx, ("fail", i), r, "failing".into(), t.bad, sub));
            }
            if failing.len() > 6 {
                rows = rows.child(more("more-fail", failing.len() - 6, t).on_click(cx.listener(|app, _, _, cx| {
                    app.show_filter(Filter::FailingCi);
                    cx.notify();
                })));
            }
            content = content.child(list_panel(t, "Failing CI", "checks on the default branch's newest commit", rows).border_color(t.bad));
        }

        let mut attention: Vec<_> = infos.iter().filter(|r| r.needs_attention()).collect();
        attention.sort_by_key(|r| std::cmp::Reverse(r.attention));
        let mut att = div().flex().flex_col();
        if attention.is_empty() {
            att = att.child(muted(t, "Nothing needs you right now.").p(px(8.)));
        }
        for (i, r) in attention.iter().take(6).enumerate() {
            let right = r.days.map(stats::short_age).unwrap_or_default();
            let sub = if r.open_issues > 0 { open_issues(r.open_issues) } else { String::new() };
            att = att.child(mini_row(t, cx, ("att", i), r, right, t.freshness(r.fresh), sub));
        }
        if attention.len() > 6 {
            att = att.child(more("more-att", attention.len() - 6, t).on_click(cx.listener(|app, _, _, cx| {
                app.go(Page::Maintenance);
                cx.notify();
            })));
        }
        let mut active: Vec<_> = infos.iter().filter(|r| r.commits_4w > 0).collect();
        active.sort_by_key(|r| std::cmp::Reverse(r.commits_4w));
        let mut act = div().flex().flex_col();
        if active.is_empty() {
            act = act.child(muted(t, "No commits in the last 4 weeks.").p(px(8.)));
        }
        for (i, r) in active.iter().take(7).enumerate() {
            let sub = r.language.clone().unwrap_or_default();
            act = act.child(mini_row(t, cx, ("active", i), r, charts::plural(r.commits_4w as u64, "commit"), t.text2, sub));
        }
        content = content.child(row2(
            list_panel(t, "Needs attention", "longest without a commit", att),
            list_panel(t, "Most active", "last 4 weeks", act),
        ));

        content = content.child(panel(
            t,
            "Commits per day",
            "last 12 months, every counted repository",
            div().child(charts::activity_panel(t, "heat", totals.first_week, &totals.daily, now, Some(48.))),
        ));

        let langs = top_languages(&totals.languages, 7);
        let lang_body = div()
            .when(langs.is_empty(), |c| c.child(muted(t, "No language data yet.")))
            .when(!langs.is_empty(), |c| c.child(charts::stacked_bar(t, "lang", &langs, &|b| stats::bytes(b))));
        let segs: Vec<(String, u64, Hsla)> = Freshness::ALL
            .iter()
            .filter(|f| totals.buckets[f.index()] > 0)
            .map(|f| (format!("{}, {}", f.label(), f.range()), totals.buckets[f.index()] as u64, t.freshness(*f).into()))
            .collect();
        content = content.child(row2(
            panel(t, "Languages", "by file size", lang_body),
            panel(t, "Last commit", "how long ago", div().child(charts::stacked_bar(t, "fresh", &segs, &|n| charts::plural_of(n, "repository", "repositories")))),
        ));

        let count = |s: CiState| infos.iter().filter(|r| r.ci == Some(s)).count();
        let (pass, fail, run) = (count(CiState::Passing), count(CiState::Failing), count(CiState::Running));
        if pass + fail + run > 0 {
            content = content.child(muted(t, format!("Checks: {pass} passing, {fail} failing, {run} running. Repositories without CI aren't counted.")));
        }
        page(self, "overview", top, content)
    }
}

/// The last line of a cut list.
fn more(id: &'static str, n: usize, t: Theme) -> gpui::Stateful<Div> {
    button(id, format!("{n} more"), Kind::Ghost, true, t).justify_start().px(px(8.)).text_size(px(12.))
}
