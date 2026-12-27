//! One repository: key numbers, CI, activity, code over time, languages and its recent commits.

use chrono::{TimeZone, Utc};
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Window};

use super::app::{App, Loadable};
use super::charts;
use super::icons::{icon, Icon};
use super::overview::{page, row2, top_languages};
use super::repos::ci_icon;
use super::theme::{Theme, MONO};
use super::widgets::{bar, button, button_with, empty_state, figure, icon_button, list_panel, muted, open_url, panel, spacer, stat_strip, tag, tag_with, tip, Kind, OneLine};
use crate::backend::github::{CiState, Details};
use crate::backend::stats::{self, Freshness};

/// Commits listed on the page.
const COMMITS_SHOWN: usize = 40;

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
        let back = icon_button("back", Icon::Back, true, t).ml(px(-6.)).tooltip(tip(vec!["Back".into(), "Esc".into()], t.dark)).on_click(cx.listener(|app, _, _, cx| {
            app.back();
            cx.notify();
        }));
        let Some(repo) = self.repo(id).cloned() else {
            let gone = empty_state(t, "Repository not found", "It may have been deleted, renamed or made inaccessible to you.");
            return page(self, "repo", bar(t).child(back), div().child(gone));
        };
        let details = self.details.get(&id).cloned().unwrap_or_default();
        let last_at = stats::last_activity(&repo, Some(&details));
        let fresh = Freshness::from_days(stats::days_since(last_at, now));

        let (html, issues, runs) = (repo.html_url.clone(), format!("{}/issues", repo.html_url), format!("{}/actions", repo.html_url));
        let mut top = bar(t)
            .child(back)
            .child(div().flex_none().text_color(t.text3).child(format!("{} /", repo.owner)))
            .child(div().flex_none().max_w(gpui::relative(0.4)).one_line().font_weight(FontWeight::SEMIBOLD).child(repo.name.clone()));
        for (on, ic, what) in [(repo.private, Icon::Lock, "Private"), (repo.fork, Icon::Fork, "Fork"), (repo.archived, Icon::Archive, "Archived")] {
            if on {
                top = top.child(div().id(what).flex_none().child(icon(ic, 13., t.text3)).tooltip(tip(vec![what.into()], t.dark)));
            }
        }
        let top = top
            .child(spacer())
            .child(button_with("issues", Some(Icon::Issue), stats::grouped(repo.open_issues), Kind::Ghost, true, t).tooltip(tip(vec!["Open issues and pull requests".into()], t.dark)).on_click(move |_, _, _| open_url(&issues)))
            .child(button_with("actions", Some(Icon::Play), "Actions", Kind::Ghost, true, t).on_click(move |_, _, _| open_url(&runs)))
            .child(button_with("clone", Some(Icon::Copy), "Clone URL", Kind::Secondary, !repo.clone_url.is_empty(), t).tooltip(tip(vec!["Copy the clone URL".into(), "C".into()], t.dark)).on_click(
                cx.listener(move |app, _, _, cx| {
                    app.copy_clone_url(id, cx);
                    cx.notify();
                }),
            ))
            .child(button_with("open", Some(Icon::External), "GitHub", Kind::Primary, true, t).tooltip(tip(vec!["Open on GitHub".into(), "O".into()], t.dark)).on_click(move |_, _, _| open_url(&html)));

        let mut about = div().flex().flex_wrap().items_center().gap(px(6.)).child(tag(t, fresh.label(), t.freshness(fresh)));
        if let Some(ci) = &details.ci {
            let text = match ci.state {
                CiState::Passing => "Checks pass",
                CiState::Failing => "Checks failing",
                CiState::Running => "Checks running",
            };
            let url = ci.url.clone();
            about = about.child(
                tag_with(t, Some(ci_icon(ci.state)), text, t.ci(ci.state))
                    .id("ci")
                    .cursor_pointer()
                    .tooltip(tip(vec!["The default branch's newest commit".into(), "See its checks on GitHub".into()], t.dark))
                    .on_click(move |_, _, _| open_url(&url)),
            );
        }
        for topic in repo.topics.iter().take(6) {
            about = about.child(tag(t, topic.clone(), t.text3));
        }
        about = about.when_some(repo.description.clone(), |d, s| d.child(div().text_color(t.text2).child(s)));

        let lines = details.lines().map(|(n, exact)| if exact { stats::grouped(n) } else { format!("≈{}", stats::grouped(n)) }).unwrap_or_else(|| "—".into());
        let last = last_at.map(|l| stats::ago(l, now)).unwrap_or_else(|| "never".into());
        let last_title = details.last_commit.as_ref().map(|c| c.title.clone()).unwrap_or_default();
        let mut content = div().child(about).child(stat_strip(
            t,
            vec![
                ("Commits", details.commit_count.map(stats::grouped).unwrap_or_else(|| "—".into()), format!("on {}", repo.default_branch), t.text),
                ("Lines of code", lines, format!("{} on GitHub", stats::bytes(repo.size_kb * 1024)), t.text),
                ("Last commit", last, last_title, t.text),
                ("Stars", stats::grouped(repo.stars), charts::plural(repo.forks, "fork"), t.text),
            ],
        ));
        if details.stats_pending {
            content = content.child(muted(t, "GitHub is still computing this repository's statistics; they come with the next sync."));
        } else if details.stats_unavailable {
            content = content.child(muted(t, "GitHub doesn't compute weekly statistics for this repository (its history is too large)."));
        }

        let (first, grid) = stats::daily_grid(details.weekly.iter(), now);
        content = content.child(panel(t, "Activity", "commits per week and day, last 12 months", div().child(charts::activity_panel(t, "rheat", first, &grid, now, Some(48.)))));

        let evolution = self.evolution_card(id, &details, t, cx);
        let langs = top_languages(&details.languages, 6);
        let langs = div()
            .when(langs.is_empty(), |c| c.child(muted(t, "No language data.")))
            .when(!langs.is_empty(), |c| c.child(charts::stacked_bar(t, "rlang", &langs, &|b| stats::bytes(b))));
        let mut side = div().flex().flex_col().flex_1().gap(px(12.)).child(panel(t, "Languages", "by file size", langs).flex_none().flex_basis(gpui::Length::Auto));
        if !details.code_frequency.is_empty() {
            let body = div().flex().flex_col().gap(px(8.)).child(charts::code_frequency(t, "freq", &details.code_frequency, 120., 80)).child(churn(t, &details.code_frequency));
            side = side.child(panel(t, "Code frequency", "lines added and removed, whole history", body));
        }
        content = content.child(row2(evolution, side));
        content = content.child(self.commit_list(id, t, now, cx));
        page(self, "repo", top, content)
    }

    fn evolution_card(&mut self, id: u64, details: &Details, t: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let c = div().flex().flex_col().gap(px(10.));
        let card = |body: gpui::Div| panel(t, "Lines of code", "the default branch over time", body);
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
                .grid_cols(2)
                .gap(px(10.))
                .child(if g.absolute {
                    figure(t, stats::grouped(last.1 as u64), "lines now", what)
                } else {
                    figure(t, signed(last.1 - first.1), "lines", format!("{what} (relative)"))
                })
                .child(figure(t, stats::grouped(peak.1.max(0) as u64), "at the peak", Utc.timestamp_opt(peak.0, 0).single().map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_default()))
                .child(figure(t, signed(change(30)), "last 30 days", from(30)))
                .child(figure(t, signed(change(365)), "last 12 months", from(365)));
            return card(c.child(figures).child(charts::growth_chart(t, "growth", &g.points, 170.)));
        }
        card(match self.commit_history.get(&id) {
            None | Some(Loadable::Loading) => c.child(muted(t, "Reading the commit history…")),
            Some(Loadable::Failed(e)) => c.child(div().text_size(px(12.)).text_color(t.bad).child(e.clone())).child(div().flex().child(
                button("reload", "Try again", Kind::Secondary, true, t).on_click(cx.listener(move |app, _, _, cx| {
                    app.load_history(id);
                    cx.notify();
                })),
            )),
            Some(Loadable::Ready(_)) => c.child(muted(t, "Not enough history to draw.")),
        })
    }

    fn commit_list(&mut self, id: u64, t: Theme, now: chrono::DateTime<Utc>, _cx: &mut Context<Self>) -> gpui::Div {
        let mut rows = div().flex().flex_col();
        let mut note = "newest first".to_string();
        match self.commit_history.get(&id) {
            None | Some(Loadable::Loading) => rows = rows.child(muted(t, "Reading the commit history…").p(px(8.))),
            Some(Loadable::Failed(_)) => rows = rows.child(muted(t, "The commits could not be read.").p(px(8.))),
            Some(Loadable::Ready(h)) if h.commits.is_empty() => rows = rows.child(muted(t, "No commits yet.").p(px(8.))),
            Some(Loadable::Ready(h)) => {
                if h.commits.len() > COMMITS_SHOWN {
                    note = format!("the newest {COMMITS_SHOWN}");
                }
                let cell = |w: f32, color: gpui::Rgba, s: String| div().w(px(w)).flex_none().one_line().text_right().text_size(px(12.)).text_color(color).child(s);
                for (i, commit) in h.commits.iter().take(COMMITS_SHOWN).enumerate() {
                    let url = commit.url.clone();
                    let hover = t.surface2;
                    rows = rows.child(
                        div()
                            .id(("commit", i))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .child(div().w(px(56.)).flex_none().font_family(MONO).text_size(px(11.5)).text_color(t.text3).child(commit.sha.chars().take(7).collect::<String>()))
                            .child(div().flex_1().min_w(px(0.)).one_line().child(commit.title.clone()))
                            .when(commit.merge, |d| d.child(tag(t, "merge", t.text3)))
                            .child(cell(56., t.good, format!("+{}", stats::grouped(commit.additions))))
                            .child(cell(56., t.bad, format!("−{}", stats::grouped(commit.deletions))))
                            .child(cell(96., t.text3, commit.author.clone()))
                            .child(cell(92., t.text3, commit.date.map(|d| stats::ago(d, now)).unwrap_or_default()))
                            .on_click(move |_, _, _| open_url(&url)),
                    );
                }
            }
        }
        list_panel(t, "Commits", note, rows)
    }
}

/// Totals under the code frequency bars.
fn churn(t: Theme, weeks: &[(i64, i64, i64)]) -> gpui::Div {
    let added: i64 = weeks.iter().map(|w| w.1).sum();
    let removed: i64 = weeks.iter().map(|w| -w.2).sum();
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(14.))
        .text_size(px(12.))
        .child(div().text_color(t.good).child(format!("+{} added", stats::grouped(added.max(0) as u64))))
        .child(div().text_color(t.bad).child(format!("−{} removed", stats::grouped(removed.max(0) as u64))))
        .child(div().text_color(t.text2).child(format!("{}{} net over {}", if added >= removed { "+" } else { "−" }, stats::grouped((added - removed).unsigned_abs()), charts::plural(weeks.len() as u64, "week"))))
}
