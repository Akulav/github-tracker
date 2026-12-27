//! Maintenance: every repository by how long ago it saw a commit, and a ranking by need.

use gpui::{div, prelude::*, px, AnyElement, Context, Window};

use super::app::App;
use super::charts;
use super::overview::{mini_row, open_issues, page};
use super::theme::Theme;
use super::widgets::{checkbox, list_panel, muted, page_bar, panel, spacer, stat_strip, tip};
use crate::backend::settings::Settings;
use crate::backend::stats::{self, Freshness};

/// Horizontal position on a log-like age axis: today at 0, `max_days` at 1.
pub fn age_x(days: i64, max_days: i64) -> f32 {
    let d = days.max(0) as f32;
    ((1.0 + d).ln() / (1.0 + max_days.max(1) as f32).ln()).clamp(0.0, 1.0)
}

/// Labels for the age axis: round ages that leave each other (and the oldest, at the end) room.
pub fn age_ticks(max_days: i64) -> Vec<(f32, String)> {
    const ROOM: f32 = 0.09;
    let mut out: Vec<(f32, String)> = vec![(0.0, "today".into())];
    for (days, label) in [(7, "1 week"), (30, "1 month"), (90, "3 months"), (365, "1 year"), (3 * 365, "3 years")] {
        let x = age_x(days, max_days);
        if days < max_days && x - out[out.len() - 1].0 >= ROOM && 1.0 - x >= ROOM {
            out.push((x, label.into()));
        }
    }
    out.push((1.0, stats::short_age(max_days)));
    out
}

impl App {
    pub fn maintenance_page(&mut self, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let d = self.derived();
        let infos = &d.counted;

        let toggle = |id: &'static str, label: &'static str, on: bool, flip: fn(&mut Settings), cx: &mut Context<Self>| {
            div().id(id).flex().flex_none().items_center().gap(px(6.)).text_size(px(12.)).text_color(t.text2).cursor_pointer().child(checkbox(t, on)).child(label).on_click(cx.listener(
                move |app, _, _, cx| {
                    flip(&mut app.settings);
                    app.mark_dirty();
                    cx.notify();
                },
            ))
        };
        let top = page_bar(t, "Maintenance", "which repositories have waited longest for a commit")
            .child(spacer())
            .child(toggle("forks", "Forks", self.settings.include_forks, |s| s.include_forks = !s.include_forks, cx))
            .child(div().w(px(6.)))
            .child(toggle("archived", "Archived", self.settings.include_archived, |s| s.include_archived = !s.include_archived, cx));

        let buckets = stat_strip(
            t,
            Freshness::ALL
                .iter()
                .map(|f| {
                    let n = d.totals.buckets[f.index()];
                    (f.label(), n.to_string(), f.range().to_string(), if n > 0 { t.freshness(*f) } else { t.text3 })
                })
                .collect(),
        );

        // One dot per repository on a log time axis, today on the left.
        let max_days = infos.iter().filter_map(|r| r.days).max().unwrap_or(365).max(30);
        let mut track = div().relative().h(px(64.)).mx(px(8.));
        let mut axis = div().relative().h(px(16.)).mx(px(8.)).text_size(px(11.)).text_color(t.text3);
        for (x, label) in age_ticks(max_days) {
            track = track.child(div().absolute().top_0().bottom_0().left(gpui::relative(x)).w(px(1.)).bg(t.line));
            let at = div().absolute().whitespace_nowrap().child(label);
            axis = axis.child(if x < 1.0 { at.left(gpui::relative(x)) } else { at.right_0() });
        }
        for (i, r) in infos.iter().enumerate() {
            let Some(days) = r.days else { continue };
            let id = r.id;
            track = track.child(
                div()
                    .id(("dot", i))
                    .absolute()
                    .left(gpui::relative(age_x(days, max_days)))
                    .ml(px(-5.))
                    .top(px(4.0 + (r.id % 5) as f32 * 11.0))
                    .size(px(10.))
                    .rounded(px(5.))
                    .bg(t.freshness(r.fresh))
                    .border_1()
                    .border_color(t.surface)
                    .cursor_pointer()
                    .tooltip(tip(vec![r.full_name.clone(), stats::since_last_commit(r.days)], t.dark))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.open_repo(id);
                        cx.notify();
                    })),
            );
        }

        let mut ranked: Vec<_> = infos.iter().filter(|r| !r.archived).collect();
        ranked.sort_by_key(|r| std::cmp::Reverse(r.attention));
        let mut rows = div().flex().flex_col();
        if ranked.is_empty() {
            rows = rows.child(muted(t, "No repositories to rank.").p(px(8.)));
        }
        for (i, r) in ranked.iter().take(50).enumerate() {
            let mut notes = vec![stats::since_last_commit(r.days)];
            if r.open_issues > 0 {
                notes.push(open_issues(r.open_issues));
            }
            if let Some(c) = r.commits {
                notes.push(charts::plural(c, "commit"));
            }
            rows = rows.child(mini_row(t, cx, ("rank", i), r, r.attention.to_string(), t.freshness(r.fresh), notes.join(" · ")));
        }

        let content = div()
            .child(buckets)
            .child(panel(t, "Time since the last commit", "hover a dot for its repository, click to open it", div().flex().flex_col().gap(px(4.)).child(track).child(axis)))
            .child(list_panel(t, "Ranked by need", "0 to 100: time since the last commit, plus open issues", rows));
        page(self, "maintenance", top, content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_axis() {
        assert!(age_x(0, 1000) == 0.0 && age_x(1000, 1000) == 1.0);
        assert!(age_x(7, 1000) < age_x(30, 1000));
    }

    #[test]
    fn labels_never_overlap() {
        for max in [30, 31, 95, 100, 365, 380, 500, 900, 4000] {
            let ticks = age_ticks(max);
            assert!(ticks.windows(2).all(|w| w[1].0 - w[0].0 >= 0.089), "{max}: {ticks:?}");
            assert_eq!(ticks.last().unwrap().0, 1.0);
        }
    }
}
