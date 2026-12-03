//! One repository: key numbers, CI, activity, code over time, languages and its recent commits.

use chrono::{TimeZone, Utc};
use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, Window};

use super::app::{App, Loadable, ToastKind};
use super::charts;
use super::overview::{page, row2, top_languages};
use super::theme::{Theme, MONO};
use super::widgets::{button, card, card_head, chip, empty_state, figure, open_url, page_header, stat_tile, tip, Kind};
use crate::backend::github::{CiState, Details};
use crate::backend::stats;

fn signed(v: i64) -> String {
    if v >= 0 {
        format!("+{}", stats::compact(v as u64))
    } else {
        format!("−{}", stats::compact(v.unsigned_abs()))
    }
}

impl App {
    pub fn repo_page(&mut self, id: u64, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Utc::now();
        let Some(repo) = self.repo(id).cloned() else {
            return page(self, "repo", div().child(empty_state(t, "Repository not found", "It may have been deleted or renamed; press F5 to sync.")));
        };
        let details = self.details.get(&id).cloned().unwrap_or_default();
        let info = self.info(&repo, now);

        let mut badges = div().flex().flex_wrap().gap(px(6.)).child(chip(t, info.fresh.label(), t.freshness(info.fresh)));
        for (on, label) in [(repo.private, "private"), (repo.fork, "fork"), (repo.archived, "archived")] {
            if on {
                badges = badges.child(chip(t, label, t.text3));
            }
        }
        for topic in repo.topics.iter().take(6) {
            badges = badges.child(chip(t, topic.clone(), t.info));
        }

        let (html, clone) = (repo.html_url.clone(), repo.clone_url.clone());
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(button("back", "← Back", Kind::Ghost, true, t).on_click(cx.listener(|app, _, _, cx| {
                app.back();
                cx.notify();
            })))
            .child(button("open", "Open on GitHub ↗", Kind::Primary, true, t).tooltip(tip(vec!["Open on GitHub".into(), "O".into()], t.dark)).on_click(move |_, _, _| open_url(&html)))
            .child(button("clone", "Copy clone URL", Kind::Secondary, !clone.is_empty(), t).on_click(cx.listener(move |app, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(clone.clone()));
                app.toast(ToastKind::Success, "Clone URL copied", clone.clone());
                cx.notify();
            })))
            .child({
                let issues = format!("{}/issues", repo.html_url);
                button("issues", format!("Issues ({})", repo.open_issues), Kind::Secondary, true, t).on_click(move |_, _, _| open_url(&issues))
            })
            .child({
                let actions_url = format!("{}/actions", repo.html_url);
                button("actions", "Actions", Kind::Secondary, true, t).on_click(move |_, _, _| open_url(&actions_url))
            });

        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(page_header(t, &repo.owner, repo.name.clone(), repo.description.clone()))
            .child(badges)
            .child(actions);

        if let Some(ci) = &details.ci {
            let (text, c) = match ci.state {
                CiState::Passing => ("Checks pass on the newest commit of the default branch", t.good),
                CiState::Failing => ("Checks are failing on the newest commit of the default branch", t.bad),
                CiState::Running => ("Checks are still running on the newest commit", t.warn),
            };
            let url = ci.url.clone();
            content = content.child(
                div()
                    .id("ci")
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(c)
                    .text_color(c)
                    .cursor_pointer()
                    .child(match ci.state {
                        CiState::Passing => "✓",
                        CiState::Failing => "✕",
                        CiState::Running => "…",
                    })
                    .child(div().flex_1().child(text))
                    .child(div().text_size(px(12.5)).child("See the checks ↗"))
                    .on_click(move |_, _, _| open_url(&url)),
            );
        }

        let lines = details.lines().map(|(n, exact)| if exact { stats::grouped(n) } else { format!("≈ {}", stats::grouped(n)) }).unwrap_or_else(|| "—".into());
        let last = info.last.map(|l| stats::ago(l, now)).unwrap_or_else(|| "never".into());
        let last_title = details.last_commit.as_ref().map(|c| charts::truncate(&c.title, 40)).unwrap_or_default();
        content = content.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(14.))
                .child(stat_tile(t, "●", t.accent, details.commit_count.map(stats::grouped).unwrap_or_else(|| "—".into()), "Commits", format!("on {}", repo.default_branch)))
                .child(stat_tile(t, "≡", t.info, lines, "Lines of code", stats::bytes(repo.size_kb * 1024)))
                .child(stat_tile(t, "◷", t.freshness(info.fresh), last, "Last commit", last_title))
                .child(stat_tile(t, "★", t.warn, stats::grouped(repo.stars), "Stars", format!("{} forks · {} issues", repo.forks, repo.open_issues))),
        );
        if details.stats_pending {
            content = content.child(div().text_size(px(12.5)).text_color(t.text3).child("GitHub is still computing this repository's statistics; they come with the next sync."));
        }

        let (first, grid) = stats::daily_grid(details.weekly.iter(), now);
        content = content.child(
            card(t)
                .child(card_head(t, "▦", "Activity", "commits per week and per day, last 12 months"))
                .child(charts::activity_panel(t, "rheat", first, &grid, now, Some(56.))),
        );

        content = content.child(row2(self.evolution_card(id, &details, t, cx), {
            let langs = top_languages(&details.languages, 6);
            card(t)
                .flex_1()
                .child(card_head(t, "</>", "Languages", "by file size"))
                .when(langs.is_empty(), |c| c.child(div().text_color(t.text3).child("No language data.")))
                .when(!langs.is_empty(), |c| c.child(charts::stacked_bar(t, "rlang", &langs, &|b| stats::bytes(b))))
                .when(!details.code_frequency.is_empty(), |c| {
                    c.child(div().h(px(8.)))
                        .child(card_head(t, "±", "Code frequency", "lines added and removed over the whole history"))
                        .child(charts::code_frequency(t, "freq", &details.code_frequency, 130., 80))
                        .child(churn(t, &details.code_frequency))
                })
        }));
        content = content.child(self.commit_list(id, t, now, cx));
        page(self, "repo", content)
    }

    fn evolution_card(&mut self, id: u64, details: &Details, t: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let c = card(t).flex_1().child(card_head(t, "↗", "Lines of code over time", "the default branch, from its first commit"));
        let history = match self.commit_history.get(&id) {
            Some(Loadable::Ready(h)) => Some(h),
            _ => None,
        };
        if let Some(g) = stats::growth(&details.code_frequency, history, Utc::now().timestamp()) {
            let (first, last) = (g.points[0], g.points[g.points.len() - 1]);
            let since = Utc.timestamp_opt(first.0, 0).single().map(|d| d.format("%b %Y").to_string()).unwrap_or_default();
            let what = match g.commits {
                Some(n) if g.partial => format!("newest {} commits only", stats::grouped(n as u64)),
                Some(n) => format!("{} commits since {since}", stats::grouped(n as u64)),
                None => format!("weekly since {since}"),
            };
            let now = Utc::now().timestamp();
            // Lines at a moment: the newest point at or before it (the first point before the start).
            let at = |ts: i64| g.points.iter().rev().find(|p| p.0 <= ts).unwrap_or(&first).1;
            let peak = g.points.iter().copied().max_by_key(|p| (p.1, p.0)).unwrap_or(last);
            let change = |days: i64| last.1 - at(now - days * 86400);
            let from = |days: i64| format!("from {}", stats::grouped(at(now - days * 86400).max(0) as u64));
            let figures = div()
                .grid()
                .grid_cols(4)
                .gap(px(10.))
                .child(if g.absolute {
                    figure(t, stats::grouped(last.1 as u64), "lines now", what)
                } else {
                    figure(t, signed(last.1 - first.1), "lines", format!("{what} (relative)"))
                })
                .child(figure(t, stats::grouped(peak.1.max(0) as u64), "at the peak", Utc.timestamp_opt(peak.0, 0).single().map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_default()))
                .child(figure(t, signed(change(30)), "last 30 days", from(30)))
                .child(figure(t, signed(change(365)), "last 12 months", from(365)));
            return c.child(figures).child(charts::growth_chart(t, "growth", &g.points, 170.));
        }
        match self.commit_history.get(&id) {
            None | Some(Loadable::Loading) => c.child(div().text_color(t.text3).child("Reading the commit history…")),
            Some(Loadable::Failed(e)) => c.child(div().text_size(px(12.5)).text_color(t.bad).child(e.clone())).child(
                button("reload", "Try again", Kind::Secondary, true, t).on_click(cx.listener(move |app, _, _, cx| {
                    app.load_history(id);
                    cx.notify();
                })),
            ),
            Some(Loadable::Ready(_)) => c.child(div().text_color(t.text3).child("Not enough history to draw.")),
        }
    }

    fn commit_list(&mut self, id: u64, t: Theme, now: chrono::DateTime<Utc>, _cx: &mut Context<Self>) -> gpui::Div {
        let mut c = card(t).child(card_head(t, "●", "Recent commits", "newest first; click one to open it on GitHub"));
        let Some(Loadable::Ready(h)) = self.commit_history.get(&id) else {
            return c.child(div().text_color(t.text3).child("Loading…"));
        };
        for (i, commit) in h.commits.iter().take(40).enumerate() {
            let url = commit.url.clone();
            let hover = t.surface2;
            c = c.child(
                div()
                    .id(("commit", i))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(div().w(px(62.)).font_family(MONO).text_size(px(12.)).text_color(t.text3).child(commit.sha.chars().take(7).collect::<String>()))
                    .child(div().flex_1().min_w(px(0.)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(commit.title.clone()))
                    .when(commit.merge, |d| d.child(chip(t, "merge", t.text3)))
                    .child(div().w(px(64.)).flex_none().text_right().text_size(px(12.)).text_color(t.good).child(format!("+{}", stats::grouped(commit.additions))))
                    .child(div().w(px(64.)).flex_none().text_right().text_size(px(12.)).text_color(t.bad).child(format!("−{}", stats::grouped(commit.deletions))))
                    .child(div().w(px(90.)).text_right().text_size(px(12.)).text_color(t.text3).child(commit.author.clone()))
                    .child(div().w(px(86.)).text_right().text_size(px(12.)).text_color(t.text3).child(commit.date.map(|d| stats::ago(d, now)).unwrap_or_default()))
                    .on_click(move |_, _, _| open_url(&url)),
            );
        }
        if h.commits.is_empty() {
            c = c.child(div().text_color(t.text3).child("No commits yet."));
        }
        c.child(div().text_size(px(11.5)).text_color(t.text3).child(shown_note(h.commits.len())))
    }
}

/// Totals under the code frequency bars.
fn churn(t: Theme, weeks: &[(i64, i64, i64)]) -> gpui::Div {
    let added: i64 = weeks.iter().map(|w| w.1).sum();
    let removed: i64 = weeks.iter().map(|w| -w.2).sum();
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(16.))
        .text_size(px(12.5))
        .child(div().text_color(t.good).child(format!("+{} added", stats::grouped(added.max(0) as u64))))
        .child(div().text_color(t.bad).child(format!("−{} removed", stats::grouped(removed.max(0) as u64))))
        .child(div().text_color(t.text2).child(format!("{}{} net over {}", if added >= removed { "+" } else { "−" }, stats::grouped((added - removed).unsigned_abs()), charts::plural(weeks.len() as u64, "week"))))
}

fn shown_note(n: usize) -> String {
    if n > 40 {
        format!("Showing 40 of the {n} commits read.")
    } else {
        String::new()
    }
}
