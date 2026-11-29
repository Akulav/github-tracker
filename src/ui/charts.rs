//! Charts: the contribution calendar, weekly bars, sparklines, stacked language bars, code frequency and the
//! lines-of-code curve. Bars and cells are elements (each with its own tooltip); the curve is painted.

use chrono::{DateTime, TimeZone, Utc};
use gpui::{canvas, div, point, prelude::*, px, Bounds, Div, Hsla, PathBuilder, Pixels, Rgba};

use super::theme::Theme;
use super::widgets::tip;
use crate::backend::stats;

pub fn week_label(ts: i64) -> String {
    Utc.timestamp_opt(ts, 0).single().map(|t| format!("week of {}", t.format("%b %-d, %Y"))).unwrap_or_default()
}

pub fn plural(n: u64, one: &str) -> String {
    format!("{} {one}{}", stats::grouped(n), if n == 1 { "" } else { "s" })
}

pub fn nice_max(max: u32) -> u32 {
    let steps = [3, 6, 9, 12, 15, 30, 45, 60, 90, 120, 150, 300, 450, 600, 900, 1200, 1500, 3000, 6000, 9000, 15000, 30000];
    steps.into_iter().find(|s| *s >= max).unwrap_or(max.div_ceil(3) * 3)
}

pub fn heat_level(v: u32, max: u32) -> u8 {
    if v == 0 {
        return 0;
    }
    match v as f32 / max.max(1) as f32 {
        f if f <= 0.25 => 1,
        f if f <= 0.5 => 2,
        f if f <= 0.75 => 3,
        _ => 4,
    }
}

pub fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// GitHub-style contribution calendar: 52 week columns × 7 day rows.
pub fn heatmap(t: Theme, id: &'static str, first_week: i64, daily: &[u32], now: DateTime<Utc>) -> Div {
    let max = daily.iter().copied().max().unwrap_or(0);
    let today = ((now.timestamp() - first_week) / 86400) as usize;
    let mut cols = div().flex().gap(px(3.));
    for w in 0..stats::WEEKS {
        let mut col = div().flex().flex_col().gap(px(3.));
        for d in 0..7 {
            let i = w * 7 + d;
            let v = daily.get(i).copied().unwrap_or(0);
            let day = first_week + i as i64 * 86400;
            let future = i > today;
            let label = Utc.timestamp_opt(day, 0).single().map(|t| t.format("%a, %b %-d").to_string()).unwrap_or_default();
            col = col.child(
                div()
                    .id((id, i))
                    .size(px(11.))
                    .rounded(px(2.5))
                    .bg(if future { t.bg } else { t.heat(heat_level(v, max)) })
                    .when(!future, |c| c.tooltip(tip(vec![plural(v as u64, "commit"), label], t.dark))),
            );
        }
        cols = cols.child(col);
    }
    let legend = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(11.))
        .text_color(t.text3)
        .child("Less")
        .children((0..5).map(|l| div().size(px(10.)).rounded(px(2.)).bg(t.heat(l))))
        .child("More");
    div().flex().flex_col().gap(px(8.)).child(div().id((id, 9999usize)).overflow_x_scroll().child(cols)).child(legend)
}

/// Bars of commits per week, each with its count.
pub fn week_bars(t: Theme, id: &'static str, values: &[u32], first_week: i64, height: f32, color: Rgba) -> Div {
    let max = nice_max(values.iter().copied().max().unwrap_or(0).max(1));
    div().h(px(height)).w_full().flex().items_end().gap(px(2.)).children(values.iter().enumerate().map(|(i, v)| {
        let h = (*v as f32 / max as f32 * height).max(if *v > 0 { 2.0 } else { 1.0 });
        div()
            .id((id, i))
            .flex_1()
            .h(px(h))
            .rounded_t(px(2.))
            .bg(if *v > 0 { color } else { t.surface3 })
            .tooltip(tip(vec![plural(*v as u64, "commit"), week_label(first_week + i as i64 * 604800)], t.dark))
    }))
}

/// A tiny bar sparkline (no tooltips: it sits in list rows).
pub fn sparkline(t: Theme, values: &[u32], w: f32, h: f32, color: Rgba) -> Div {
    let max = values.iter().copied().max().unwrap_or(0).max(1);
    div().w(px(w)).h(px(h)).flex().items_end().gap(px(1.)).children(values.iter().map(|v| {
        div().flex_1().h(px((*v as f32 / max as f32 * h).max(1.))).rounded(px(1.)).bg(if *v > 0 { color } else { t.surface3 })
    }))
}

/// One bar split by share (languages): segments with tooltips, and a legend under it.
pub fn stacked_bar(t: Theme, id: &'static str, segments: &[(String, u64, Hsla)], unit: &dyn Fn(u64) -> String) -> Div {
    let total: u64 = segments.iter().map(|s| s.1).sum::<u64>().max(1);
    let bar = div().h(px(10.)).w_full().flex().rounded(px(5.)).overflow_hidden().gap(px(2.)).children(segments.iter().enumerate().map(|(i, (name, v, c))| {
        let share = *v as f32 / total as f32;
        div().id((id, i)).h_full().flex_grow().flex_basis(gpui::relative(share)).bg(*c).tooltip(tip(
            vec![name.clone(), format!("{} · {:.1}%", unit(*v), share * 100.0)],
            t.dark,
        ))
    }));
    let legend = div().flex().flex_wrap().gap_x(px(14.)).gap_y(px(6.)).children(segments.iter().map(|(name, v, c)| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.5))
            .child(super::widgets::dot(*c, 9.))
            .child(div().text_color(t.text).child(name.clone()))
            .child(div().text_color(t.text3).child(format!("{:.1}%", *v as f32 * 100.0 / total as f32)))
    }));
    div().flex().flex_col().gap(px(12.)).child(bar).child(legend)
}

/// Additions up, deletions down, per period (whole history folded into at most `max_bars` bars).
pub fn code_frequency(t: Theme, id: &'static str, weeks: &[(i64, i64, i64)], height: f32, max_bars: usize) -> Div {
    if weeks.is_empty() {
        return div();
    }
    let per = weeks.len().div_ceil(max_bars.max(1));
    let bars: Vec<(i64, i64, i64)> = weeks
        .chunks(per)
        .map(|c| (c[0].0, c.iter().map(|w| w.1).sum::<i64>(), c.iter().map(|w| w.2).sum::<i64>()))
        .collect();
    let max = bars.iter().map(|b| b.1.max(-b.2)).max().unwrap_or(1).max(1) as f32;
    let half = height / 2.0;
    div().h(px(height)).w_full().flex().gap(px(2.)).children(bars.iter().enumerate().map(|(i, (week, add, del))| {
        let up = (*add as f32 / max * half).max(if *add > 0 { 1.5 } else { 0. });
        let down = (-*del as f32 / max * half).max(if *del < 0 { 1.5 } else { 0. });
        div()
            .id((id, i))
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .child(div().h(px(half)).flex().flex_col().justify_end().child(div().h(px(up)).rounded_t(px(1.5)).bg(t.good)))
            .child(div().h(px(half)).child(div().h(px(down)).rounded_b(px(1.5)).bg(t.bad)))
            .tooltip(tip(
                vec![
                    format!("+{} / −{} lines", stats::grouped(*add as u64), stats::grouped(del.unsigned_abs())),
                    if per == 1 { week_label(*week) } else { format!("{} weeks from {}", per, week_label(*week).trim_start_matches("week of ")) },
                ],
                t.dark,
            ))
    }))
}

/// A painted line with the area under it (lines of code after each commit, oldest left).
pub fn line_chart(t: Theme, values: Vec<f32>, height: f32, color: Rgba) -> impl IntoElement {
    let (line, area, base) = (color, { let mut c = color; c.a = 0.16; c }, t.line);
    canvas(
        move |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let n = values.len();
            if n < 2 {
                return;
            }
            let (min, max) = values.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            let span = (max - min).max(1.0);
            let (x0, y0) = (bounds.origin.x, bounds.origin.y);
            let (w, h) = (bounds.size.width, bounds.size.height - px(4.));
            let pt = |i: usize, v: f32| point(x0 + w * (i as f32 / (n - 1) as f32), y0 + px(2.) + h * (1.0 - (v - min) / span));
            let mut fill = PathBuilder::fill();
            fill.move_to(point(x0, y0 + bounds.size.height));
            for (i, v) in values.iter().enumerate() {
                fill.line_to(pt(i, *v));
            }
            fill.line_to(point(x0 + w, y0 + bounds.size.height));
            fill.close();
            if let Ok(p) = fill.build() {
                window.paint_path(p, area);
            }
            let mut stroke = PathBuilder::stroke(px(2.));
            stroke.move_to(pt(0, values[0]));
            for (i, v) in values.iter().enumerate().skip(1) {
                stroke.line_to(pt(i, *v));
            }
            if let Ok(p) = stroke.build() {
                window.paint_path(p, line);
            }
            let mut axis = PathBuilder::stroke(px(1.));
            axis.move_to(point(x0, y0 + bounds.size.height - px(0.5)));
            axis.line_to(point(x0 + w, y0 + bounds.size.height - px(0.5)));
            if let Ok(p) = axis.build() {
                window.paint_path(p, base);
            }
        },
    )
    .w_full()
    .h(px(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales() {
        assert_eq!(nice_max(1), 3);
        assert_eq!(nice_max(14), 15);
        assert_eq!(nice_max(100_000), 100_002);
        assert_eq!(heat_level(0, 10), 0);
        assert_eq!(heat_level(1, 10), 1);
        assert_eq!(heat_level(10, 10), 4);
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(plural(1, "commit"), "1 commit");
    }
}
