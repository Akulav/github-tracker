//! Maintenance radar: every repository by how long ago it saw a commit, and a ranking by need.

use chrono::Utc;
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Window};

use super::app::App;
use super::charts;
use super::derive::RepoInfo;
use super::overview::{mini_row, page};
use super::theme::Theme;
use super::widgets::{card, card_head, page_header, tip};
use crate::backend::stats::{self, Freshness};

/// Horizontal position on a log-like age axis: today at 0, `max_days` at 1.
pub fn age_x(days: i64, max_days: i64) -> f32 {
    let d = days.max(0) as f32;
    ((1.0 + d).ln() / (1.0 + max_days.max(1) as f32).ln()).clamp(0.0, 1.0)
}

impl App {
    pub fn maintenance_page(&mut self, t: Theme, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Utc::now();
        let counted: Vec<_> = self.counted().into_iter().cloned().collect();
        let infos = self.infos(counted.iter(), now);
        let mut counts = [0usize; 6];
        for r in &infos {
            counts[r.fresh.index()] += 1;
        }

        let mut buckets = div().flex().flex_wrap().gap(px(12.));
        for f in Freshness::ALL {
            let c = t.freshness(f);
            buckets = buckets.child(
                card(t)
                    .flex_1()
                    .min_w(px(140.))
                    .gap(px(4.))
                    .p(px(14.))
                    .child(div().flex().items_center().gap(px(8.)).child(super::widgets::dot(c, 9.)).child(div().font_weight(FontWeight::SEMIBOLD).text_color(c).child(f.label())))
                    .child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).child(counts[f.index()].to_string()))
                    .child(div().text_size(px(11.5)).text_color(t.text3).child(f.range())),
            );
        }

        // The radar: one dot per repository on a log time axis (today left).
        let max_days = infos.iter().filter_map(|r| r.days).max().unwrap_or(365).max(30);
        let mut track = div().relative().h(px(70.)).w_full().rounded(px(10.)).bg(t.surface2);
        for (i, r) in infos.iter().filter(|r| r.days.is_some()).enumerate() {
            let x = age_x(r.days.unwrap_or(0), max_days);
            let y = 10.0 + ((r.id % 5) as f32) * 10.0;
            let id = r.id;
            track = track.child(
                div()
                    .id(("dot", i))
                    .absolute()
                    .left(gpui::relative(x * 0.97))
                    .top(px(y))
                    .size(px(10.))
                    .rounded(px(5.))
                    .bg(t.freshness(r.fresh))
                    .cursor_pointer()
                    .tooltip(tip(vec![r.full_name.clone(), r.days.map(|d| format!("{} since the last commit", stats::short_age(d))).unwrap_or_default()], t.dark))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.open_repo(id);
                        cx.notify();
                    })),
            );
        }
        let mut axis = div().relative().h(px(16.)).w_full().text_size(px(11.)).text_color(t.text3);
        for (days, label) in [(0, "today".to_string()), (7, "a week".into()), (30, "a month".into()), (90, "3 months".into()), (365, "a year".into()), (max_days, stats::short_age(max_days))] {
            if days > max_days || (days == 365 && max_days < 500) {
                continue;
            }
            axis = axis.child(div().absolute().left(gpui::relative(age_x(days, max_days) * 0.95)).child(label));
        }
        let mut ranked: Vec<&RepoInfo> = infos.iter().filter(|r| !r.archived).collect();
        ranked.sort_by_key(|r| std::cmp::Reverse(r.attention));
        let mut rank = card(t).child(card_head(t, "#", "Ranked by need", "attention score: mostly time since the last commit, plus open issues"));
        for (i, r) in ranked.iter().take(30).enumerate() {
            let sub = format!(
                "{} · {} open issues{}",
                r.days.map(|d| format!("{} since the last commit", stats::short_age(d))).unwrap_or_else(|| "no commits".into()),
                r.open_issues,
                r.commits.map(|c| format!(" · {}", charts::plural(c, "commit"))).unwrap_or_default()
            );
            rank = rank.child(mini_row(t, cx, ("rank", i), r, format!("{}", r.attention), t.freshness(r.fresh), sub));
        }

        let include_forks = self.settings.include_forks;
        let include_archived = self.settings.include_archived;
        let toggles = div()
            .flex()
            .gap(px(14.))
            .text_size(px(12.5))
            .text_color(t.text2)
            .child(div().id("forks").cursor_pointer().child(format!("{} Include forks", if include_forks { "☑" } else { "☐" })).on_click(cx.listener(|app, _, _, cx| {
                app.settings.include_forks = !app.settings.include_forks;
                app.mark_dirty();
                cx.notify();
            })))
            .child(div().id("archived").cursor_pointer().child(format!("{} Include archived", if include_archived { "☑" } else { "☐" })).on_click(cx.listener(|app, _, _, cx| {
                app.settings.include_archived = !app.settings.include_archived;
                app.mark_dirty();
                cx.notify();
            })));

        let content = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(page_header(t, "Maintenance", "Maintenance radar", Some("Every repository by how long ago it saw a commit. The further right, the more it needs you.".into())))
            .child(toggles)
            .child(buckets)
            .child(card(t).child(card_head(t, "◷", "Time since last commit", "log scale, today on the left · hover a dot for details, click to open")).child(track).child(axis))
            .child(rank);
        page(self, "maintenance", content)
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
}
