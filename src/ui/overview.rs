//! Overview: totals, activity over the year, languages, freshness, what's active, what needs attention, and
//! failing CI. Also the page frame and the small repository rows the other pages share.

use chrono::Utc;
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Hsla, Window};

use super::app::{App, Page};
use super::charts;
use super::derive::RepoInfo;
use super::theme::{language_color, Theme};
use super::widgets::{card, card_head, chip, dot, empty_state, page_header, stat_tile};
use crate::backend::github::CiState;
use crate::backend::stats::{self, Freshness};

/// A page: scrolls, keeps a readable width, the same padding everywhere.
pub fn page(app: &App, id: &'static str, content: Div) -> AnyElement {
    div()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&app.page_scroll)
        .child(div().w_full().max_w(px(1280.)).mx_auto().p(px(28.)).flex().flex_col().gap(px(18.)).child(content))
        .into_any_element()
}

pub fn row2(a: impl IntoElement, b: impl IntoElement) -> Div {
    div().flex().flex_wrap().gap(px(18.)).child(div().flex_1().min_w(px(360.)).flex().flex_col().child(a)).child(div().flex_1().min_w(px(360.)).flex().flex_col().child(b))
}

/// One repository in a short list: clickable, name and a note, something on the right.
pub fn mini_row(t: Theme, cx: &mut Context<App>, key: (&'static str, usize), r: &RepoInfo, right: String, right_color: gpui::Rgba, sub: String) -> impl IntoElement {
    let id = r.id;
    let hover = t.surface2;
    div()
        .id(key)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .py(px(7.))
        .rounded(px(10.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(dot(t.freshness(r.fresh), 8.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .child(div().font_weight(FontWeight::MEDIUM).whitespace_nowrap().overflow_hidden().text_ellipsis().child(r.name.clone()))
                .child(div().text_size(px(12.)).text_color(t.text3).child(sub)),
        )
        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(right_color).child(right))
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

impl App {
    pub fn overview_page(&mut self, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Utc::now();
        let counted: Vec<_> = self.counted().into_iter().cloned().collect();
        let totals = stats::totals(counted.iter(), &self.details, now);
        let infos = self.infos(counted.iter(), now);
        let user = self.session().map(|s| s.user.clone()).unwrap_or_default();
        let first = user.name.as_deref().and_then(|n| n.split_whitespace().next()).unwrap_or(&user.login).to_string();
        let synced = self.synced_at.map(|s| format!("synced {}", stats::ago(s, now))).unwrap_or_else(|| "not synced yet".into());

        let mut content = div().flex().flex_col().gap(px(18.)).child(page_header(
            t,
            "Overview",
            format!("Hey, {first}"),
            Some(format!("{} repositories · {synced}", totals.repos)),
        ));
        if counted.is_empty() {
            let (title, body) = if self.sync.running {
                ("Fetching your repositories…", "The first sync reads every repository's statistics; it takes a moment.")
            } else {
                ("No repositories yet", "Press F5 to sync, or check the filters in Settings.")
            };
            return page(self, "overview", content.child(empty_state(t, title, body)));
        }

        let lines = if totals.lines_estimated { format!("≈ {}", stats::compact(totals.lines)) } else { stats::compact(totals.lines) };
        content = content.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(14.))
                .child(stat_tile(t, "⑂", t.brand_a, totals.repos.to_string(), "Repositories", format!("{} private", totals.private)))
                .child(stat_tile(t, "●", t.accent, stats::compact(totals.commits), "Commits", "on default branches"))
                .child(stat_tile(t, "≡", t.info, lines, "Lines of code", if totals.lines_estimated { "some estimated from size" } else { "added minus removed" }))
                .child(stat_tile(t, "★", t.warn, stats::compact(totals.stars), "Stars", format!("{} forks", stats::compact(totals.forks))))
                .child(stat_tile(t, "↗", t.good, totals.commits_30d.to_string(), "Last 30 days", format!("{}-day streak", totals.streak))),
        );

        // Failing CI first: it's what most likely needs you today.
        let failing: Vec<RepoInfo> = {
            let ids: Vec<u64> = self.failing().iter().map(|r| r.id).collect();
            infos.iter().filter(|i| ids.contains(&i.id)).cloned().collect()
        };
        if !failing.is_empty() {
            let mut c = card(t).border_color(t.bad).child(card_head(t, "✕", "Failing CI", "the newest commit's checks failed on these default branches"));
            for (i, r) in failing.iter().take(8).enumerate() {
                let sub = r.last.map(|l| format!("last commit {}", stats::ago(l, now))).unwrap_or_default();
                c = c.child(mini_row(t, cx, ("fail", i), r, "failing".into(), t.bad, sub));
            }
            content = content.child(c);
        }

        let weekly = stats::weekly_from_grid(&totals.daily);
        let langs = top_languages(&totals.languages, 7);
        content = content.child(row2(
            card(t)
                .child(card_head(t, "↗", "Commit activity", "commits per week, last 12 months"))
                .child(charts::week_bars(t, "wk", &weekly, totals.first_week, 120., t.accent)),
            card(t)
                .child(card_head(t, "</>", "Languages", "share of the code, by file size"))
                .when(langs.is_empty(), |c| c.child(div().text_color(t.text3).child("No language data yet.")))
                .when(!langs.is_empty(), |c| c.child(charts::stacked_bar(t, "lang", &langs, &|b| stats::bytes(b)))),
        ));
        content = content.child(
            card(t)
                .child(card_head(t, "▦", "Contribution calendar", "commits per day across all counted repositories"))
                .child(charts::activity_panel(t, "heat", totals.first_week, &totals.daily, now, None)),
        );

        // Freshness buckets.
        let segs: Vec<(String, u64, Hsla)> =
            Freshness::ALL.iter().map(|f| (format!("{} · {}", f.label(), f.range()), totals.buckets[f.index()] as u64, t.freshness(*f).into())).collect();
        let fresh_card = card(t)
            .child(card_head(t, "◷", "Freshness", "time since each repository's last commit"))
            .child(charts::stacked_bar(t, "fresh", &segs, &|n| format!("{n} repositories")));

        let mut active: Vec<&RepoInfo> = infos.iter().filter(|r| r.commits_4w > 0).collect();
        active.sort_by_key(|r| std::cmp::Reverse(r.commits_4w));
        let mut active_card = card(t).child(card_head(t, "ϟ", "Most active", "commits in the last 4 weeks"));
        if active.is_empty() {
            active_card = active_card.child(div().text_color(t.text3).child("No commits in the last 4 weeks."));
        }
        for (i, r) in active.iter().take(6).enumerate() {
            let sub = r.language.clone().unwrap_or_default();
            active_card = active_card.child(mini_row(t, cx, ("active", i), r, charts::plural(r.commits_4w as u64, "commit"), t.accent, sub));
        }
        content = content.child(row2(fresh_card, active_card));

        let mut attention: Vec<&RepoInfo> = infos.iter().filter(|r| !r.archived && matches!(r.fresh, Freshness::Stale | Freshness::Dormant)).collect();
        attention.sort_by_key(|r| std::cmp::Reverse(r.attention));
        let mut att = card(t).child(
            div()
                .flex()
                .items_center()
                .child(div().flex_1().child(card_head(t, "⚑", "Needs attention", "longest without a commit")))
                .child(div().id("all-att").text_size(px(12.5)).text_color(t.info).cursor_pointer().child("See all →").on_click(cx.listener(|app, _, _, cx| {
                    app.go(Page::Maintenance);
                    cx.notify();
                }))),
        );
        if attention.is_empty() {
            att = att.child(div().text_color(t.text3).child("Nothing needs you right now."));
        }
        for (i, r) in attention.iter().take(6).enumerate() {
            let sub = format!("{} · {} open issues", r.fresh.label(), r.open_issues);
            let right = r.days.map(stats::short_age).unwrap_or_default();
            att = att.child(mini_row(t, cx, ("att", i), r, right, t.freshness(r.fresh), sub));
        }
        let ci_counts = infos.iter().fold((0, 0, 0), |(p, f, r), i| match i.ci {
            Some(CiState::Passing) => (p + 1, f, r),
            Some(CiState::Failing) => (p, f + 1, r),
            Some(CiState::Running) => (p, f, r + 1),
            None => (p, f, r),
        });
        let ci_card = card(t)
            .child(card_head(t, "✓", "Checks", "CI on each default branch's newest commit"))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(chip(t, format!("{} passing", ci_counts.0), t.good))
                    .child(chip(t, format!("{} failing", ci_counts.1), t.bad))
                    .child(chip(t, format!("{} running", ci_counts.2), t.warn)),
            )
            .child(div().text_size(px(12.)).text_color(t.text3).child("Repositories without CI aren't counted. A notice appears when a repository's checks turn red."));
        content = content.child(row2(att, ci_card));
        page(self, "overview", content)
    }
}
