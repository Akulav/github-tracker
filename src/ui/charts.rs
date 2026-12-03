//! Charts: the contribution calendar, weekly bars, sparklines, stacked language bars, code frequency and the
//! lines-of-code growth chart. Bars and cells are elements (each with its own tooltip); the curve is painted.

use chrono::{DateTime, TimeZone, Utc};
use gpui::{canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, Bounds, Div, Hsla, PathBuilder, Pixels, Rgba};

use super::theme::Theme;
use super::widgets::{figure, tip};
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

const CELL: f32 = 11.;
const GAP: f32 = 3.;
const DAY_AXIS: f32 = 30.;

/// GitHub-style contribution calendar: 52 week columns × 7 day rows, with month and weekday labels.
/// With `bars`, a bar per week (that tall) sits over its column, its count on hover and the
/// busiest week's count on the axis.
pub fn heatmap(t: Theme, id: &'static str, first_week: i64, daily: &[u32], now: DateTime<Utc>, bars: Option<f32>) -> Div {
    let max = daily.iter().copied().max().unwrap_or(0);
    let today = ((now.timestamp() - first_week) / 86400) as usize;
    let col_w = CELL + GAP;
    let mut cols = div().flex().gap(px(GAP));
    for w in 0..stats::WEEKS {
        let mut col = div().flex().flex_col().gap(px(GAP));
        for d in 0..7 {
            let i = w * 7 + d;
            let v = daily.get(i).copied().unwrap_or(0);
            let day = first_week + i as i64 * 86400;
            let future = i > today;
            let label = Utc.timestamp_opt(day, 0).single().map(|t| t.format("%a, %b %-d").to_string()).unwrap_or_default();
            col = col.child(
                div()
                    .id((id, i))
                    .size(px(CELL))
                    .rounded(px(2.5))
                    .bg(if future { t.bg } else { t.heat(heat_level(v, max)) })
                    .when(!future, |c| c.tooltip(tip(vec![plural(v as u64, "commit"), label], t.dark))),
            );
        }
        cols = cols.child(col);
    }
    let small = |d: Div| d.text_size(px(10.5)).text_color(t.text3);

    // Month names over the week a month starts in.
    let mut months = small(div().relative().h(px(14.)).ml(px(DAY_AXIS)));
    let mut last_month = None;
    for w in 0..stats::WEEKS {
        let Some(d) = Utc.timestamp_opt(first_week + w as i64 * 604800, 0).single() else { continue };
        let m = d.format("%b").to_string();
        // Skip a partial first month whose name would collide with the next one.
        if last_month.as_ref() != Some(&m) && !(w == 0 && d.format("%d").to_string().parse::<u32>().unwrap_or(1) > 24) {
            months = months.child(div().absolute().left(px(w as f32 * col_w)).child(m.clone()));
        }
        last_month = Some(m);
    }
    let days = small(div().w(px(DAY_AXIS)).flex_none().flex().flex_col().gap(px(GAP)))
        .children(["", "Mon", "", "Wed", "", "Fri", ""].map(|l| div().h(px(CELL)).flex().items_center().child(l)));

    let mut chart = div().flex().flex_col().gap(px(4.));
    if let Some(h) = bars {
        let weekly = stats::weekly_from_grid(daily);
        let top = weekly.iter().copied().max().unwrap_or(0);
        let scale = top.max(1) as f32;
        let axis = small(div().w(px(DAY_AXIS)).h(px(h)).flex_none().flex().flex_col().justify_between())
            .child(if top > 0 { stats::grouped(top as u64) } else { String::new() })
            .child("0");
        let row = div().h(px(h)).flex().items_end().gap(px(GAP)).children(weekly.iter().enumerate().map(|(i, v)| {
            let bh = if *v > 0 { (*v as f32 / scale * h).max(2.) } else { 1. };
            div()
                .id((id, 10_000 + i))
                .w(px(CELL))
                .h(px(bh))
                .rounded_t(px(2.))
                .bg(if *v > 0 { t.accent } else { t.surface3 })
                .tooltip(tip(vec![plural(*v as u64, "commit"), week_label(first_week + i as i64 * 604800)], t.dark))
        }));
        chart = chart.child(div().flex().child(axis).child(row)).child(div().h(px(4.)));
    }
    chart = chart.child(months).child(div().flex().child(days).child(cols));

    let legend = small(div().flex().items_center().gap(px(4.)).ml(px(DAY_AXIS)))
        .child("Less")
        .children((0..5).map(|l| div().size(px(10.)).rounded(px(2.)).bg(t.heat(l))))
        .child("More");
    div().flex().flex_col().gap(px(8.)).child(div().id((id, 9999usize)).overflow_x_scroll().child(chart)).child(legend)
}

/// The calendar's natural width (day labels + 52 columns), for laying things out beside it.
pub fn heatmap_width() -> f32 {
    DAY_AXIS + stats::WEEKS as f32 * (CELL + GAP) - GAP
}

/// The calendar with its numbers beside it (they wrap under it when the window is narrow).
pub fn activity_panel(t: Theme, id: &'static str, first_week: i64, daily: &[u32], now: DateTime<Utc>, bars: Option<f32>) -> Div {
    let a = stats::activity(first_week, daily, now);
    let day = |ts: i64| Utc.timestamp_opt(ts, 0).single().map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_default();
    let figures = div()
        .flex_1()
        .min_w(px(260.))
        .grid()
        .grid_cols(2)
        .gap(px(10.))
        .child(figure(t, stats::grouped(a.total), "commits", "in the last 12 months".into()))
        .child(figure(t, stats::grouped(a.last_30 as u64), "commits", "in the last 30 days".into()))
        .child(figure(t, a.active_days.to_string(), "active days", format!("{:.0}% of the days", a.active_days as f32 * 100. / 365.)))
        .child(figure(t, a.streak.to_string(), "day streak", format!("longest: {}", plural(a.longest_streak as u64, "day"))))
        .child(figure(
            t,
            a.busiest_day.map(|d| d.1.to_string()).unwrap_or_else(|| "—".into()),
            "on the busiest day",
            a.busiest_day.map(|d| day(d.0)).unwrap_or_default(),
        ))
        .child(figure(
            t,
            a.busiest_week.map(|w| w.1.to_string()).unwrap_or_else(|| "—".into()),
            "in the busiest week",
            a.busiest_week.map(|w| format!("from {}", day(w.0))).unwrap_or_default(),
        ));
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(28.))
        .child(div().flex_none().max_w_full().w(px(heatmap_width())).child(heatmap(t, id, first_week, daily, now, bars)))
        .child(figures)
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
            .child(div().text_color(t.text3).child(format!("{:.1}% · {}", *v as f32 * 100.0 / total as f32, unit(*v))))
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
    let max = outlier_cap(bars.iter().map(|b| b.1.max(-b.2)).collect()) as f32;
    let half = height / 2.0;
    div().h(px(height)).w_full().flex().gap(px(2.)).children(bars.iter().enumerate().map(|(i, (week, add, del))| {
        // Bars past the cap (a first commit or a vendored import) are drawn full height.
        let up = (*add as f32 / max).min(1.) * half;
        let up = up.max(if *add > 0 { 1.5 } else { 0. });
        let down = (-*del as f32 / max).min(1.) * half;
        let down = down.max(if *del < 0 { 1.5 } else { 0. });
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

/// The scale for bars where one or two can dwarf the rest: the largest value, unless it is more than
/// three times the 90th percentile, then three times that.
pub fn outlier_cap(mut v: Vec<i64>) -> i64 {
    v.retain(|x| *x > 0);
    if v.is_empty() {
        return 1;
    }
    v.sort_unstable();
    let p90 = v[(v.len() - 1) * 9 / 10];
    v[v.len() - 1].min(p90 * 3).max(1)
}

/// A round step for `ticks` gridlines over `0..=max` (1, 2, 2.5 or 5 × 10ⁿ, at least 1), and how many
/// steps reach `max`.
pub fn nice_ticks(max: f64, ticks: usize) -> (f64, usize) {
    let raw = (max / ticks.max(1) as f64).max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
    (step, ((max / step).ceil() as usize).max(1))
}

/// Lines of code over time: a line over a soft area on a real time axis that starts at zero, with
/// gridlines, labelled axes and a tooltip per slice of time. `points` are (unix time, lines), oldest
/// first. The plot grows to fill its parent's height, never under `min_height`.
pub fn growth_chart(t: Theme, id: &'static str, points: &[(i64, i64)], min_height: f32) -> Div {
    let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) else {
        return div();
    };
    let (t0, t1) = (first.0, last.0.max(first.0 + 1));
    let top = points.iter().map(|p| p.1).max().unwrap_or(0).max(1);
    let (step, ticks) = nice_ticks(top as f64, 4);
    let ymax = step * ticks as f64;
    let xy: Vec<(f32, f32)> = points.iter().map(|(ts, v)| (((ts - t0) as f64 / (t1 - t0) as f64) as f32, (*v as f64 / ymax) as f32)).collect();

    let (stroke_c, grid, base) = (t.accent, t.line, t.line2);
    let (mut soft, mut clear) = (t.accent, t.accent);
    soft.a = if t.dark { 0.30 } else { 0.24 };
    clear.a = 0.0;
    let dot_ring = t.surface;
    let plot = canvas(
        move |_, _, _| (),
        move |b: Bounds<Pixels>, _, window, _| {
            let (x0, y0, w, h) = (b.origin.x, b.origin.y, b.size.width, b.size.height);
            let at = |(fx, fy): (f32, f32)| point(x0 + w * fx, y0 + h * (1.0 - fy));
            for k in 0..=ticks {
                let y = (y0 + h * (k as f32 / ticks as f32)).floor() + px(0.5);
                let mut g = PathBuilder::stroke(px(1.));
                g.move_to(point(x0, y));
                g.line_to(point(x0 + w, y));
                if let Ok(p) = g.build() {
                    window.paint_path(p, if k == ticks { base } else { grid });
                }
            }
            if xy.len() >= 2 {
                let mut fill = PathBuilder::fill();
                fill.move_to(point(x0 + w * xy[0].0, y0 + h));
                for p in &xy {
                    fill.line_to(at(*p));
                }
                fill.line_to(point(x0 + w * xy[xy.len() - 1].0, y0 + h));
                fill.close();
                if let Ok(p) = fill.build() {
                    window.paint_path(p, linear_gradient(180., linear_color_stop(soft, 0.), linear_color_stop(clear, 1.)));
                }
                let mut line = PathBuilder::stroke(px(2.));
                line.move_to(at(xy[0]));
                for p in &xy[1..] {
                    line.line_to(at(*p));
                }
                if let Ok(p) = line.build() {
                    window.paint_path(p, stroke_c);
                }
            }
            // The newest value, marked.
            let end = at(xy[xy.len() - 1]);
            for (r, c) in [(px(5.), dot_ring), (px(3.5), stroke_c)] {
                window.paint_quad(gpui::fill(Bounds::centered_at(end, gpui::size(r * 2., r * 2.)), c).corner_radii(r));
            }
        },
    )
    .absolute()
    .size_full();

    // Hover: equal slices of time, each showing the size at its end.
    let slices = points.len().clamp(1, 96);
    let span = (t1 - t0) as f64;
    let band = t.line;
    let mut j = 0;
    let hover = div().absolute().size_full().flex().children((0..slices).map(|i| {
        let end = t0 + (span * (i + 1) as f64 / slices as f64).round() as i64;
        while j + 1 < points.len() && points[j + 1].0 <= end {
            j += 1;
        }
        let (ts, v) = points[j];
        let date = Utc.timestamp_opt(ts, 0).single().map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_default();
        div().id((id, i)).flex_1().h_full().hover(move |s| s.bg(band)).tooltip(tip(vec![plural(v as u64, "line"), date], t.dark))
    }));

    const AXIS: f32 = 46.;
    let y_labels = div().relative().w(px(AXIS)).flex_none().text_size(px(11.)).text_color(t.text3).children((0..=ticks).map(|k| {
        let v = (step * (ticks - k) as f64) as u64;
        div()
            .absolute()
            .right(px(8.))
            .top(gpui::relative(k as f32 / ticks as f32))
            .mt(px(-7.5))
            .child(stats::compact(v))
    }));
    let long = t1 - t0 > 120 * 86400;
    let fmt = |ts: i64| Utc.timestamp_opt(ts, 0).single().map(|d| d.format(if long { "%b %Y" } else { "%b %-d" }).to_string()).unwrap_or_default();
    let x_labels = div()
        .flex()
        .justify_between()
        .pl(px(AXIS))
        .text_size(px(11.))
        .text_color(t.text3)
        .child(fmt(t0))
        .child(fmt(t0 + (t1 - t0) / 2))
        .child(fmt(t1));

    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(6.))
        .pt(px(8.))
        .child(div().flex_1().min_h(px(min_height)).flex().child(y_labels).child(div().relative().flex_1().child(plot).child(hover)))
        .child(x_labels)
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
        assert_eq!(nice_ticks(4100., 4), (2000., 3));
        assert_eq!(nice_ticks(1., 4), (1., 1));
        assert_eq!(nice_ticks(9_000., 4), (2500., 4));
        let mut v = vec![10; 20];
        v.push(5000);
        assert_eq!(outlier_cap(v), 30, "one huge week doesn't flatten the rest");
        assert_eq!(outlier_cap(vec![3, 9, 6]), 9);
        assert_eq!(outlier_cap(vec![0, -4]), 1);
    }
}
