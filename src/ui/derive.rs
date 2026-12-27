//! What the pages draw from, computed when the data changes (or a minute passes) and shared between
//! frames: hovering a row redraws the window, which must not add up every repository again.

use std::rc::Rc;

use chrono::{DateTime, Utc};

use super::app::{App, Filter};
use super::repos::{matches_filter, matches_search, sort};
use crate::backend::github::{CiState, Repo};
use crate::backend::settings::SortKey;
use crate::backend::stats::{self, Freshness, Totals};

pub struct RepoInfo {
    pub id: u64,
    pub name: String,
    pub full_name: String,
    pub owner: String,
    pub owned: bool,
    pub description: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    pub private: bool,
    pub fork: bool,
    pub archived: bool,
    pub stars: u64,
    pub open_issues: u64,
    pub last: Option<DateTime<Utc>>,
    pub days: Option<i64>,
    pub fresh: Freshness,
    pub commits: Option<u64>,
    pub lines: Option<(u64, bool)>,
    /// Commits per week, last 26 weeks (for sparklines).
    pub recent_weeks: Vec<u32>,
    pub commits_4w: u32,
    pub attention: u32,
    pub ci: Option<CiState>,
    pub html_url: String,
}

impl RepoInfo {
    pub fn needs_attention(&self) -> bool {
        !self.archived && matches!(self.fresh, Freshness::Stale | Freshness::Dormant)
    }
    pub fn failing(&self) -> bool {
        !self.archived && self.ci == Some(CiState::Failing)
    }
}

pub struct Derived {
    /// The minute it was computed in: ages move on.
    minute: i64,
    /// Every repository, most recent commit first.
    pub all: Vec<Rc<RepoInfo>>,
    /// Those counted in the overview and maintenance pages (per the settings), same order.
    pub counted: Vec<Rc<RepoInfo>>,
    pub totals: Totals,
    /// How many of `counted` need attention.
    pub attention: usize,
    /// How many of `all` have failing checks.
    pub failing: usize,
}

/// The repository list as last shown, and the question it answers.
pub struct Visible {
    query: String,
    filter: Filter,
    sort: (SortKey, bool),
    rows: Rc<Vec<Rc<RepoInfo>>>,
}

impl App {
    /// The repositories, their details or a setting changed.
    pub fn touch(&mut self) {
        self.derived = None;
        self.visible = None;
    }

    fn info(&self, r: &Repo, now: DateTime<Utc>) -> RepoInfo {
        let d = self.details.get(&r.id);
        let last = stats::last_activity(r, d);
        let days = stats::days_since(last, now);
        let (_, grid) = stats::daily_grid(d.map(|d| d.weekly.as_slice()).unwrap_or(&[]), now);
        let weekly = stats::weekly_from_grid(&grid);
        RepoInfo {
            id: r.id,
            name: r.name.clone(),
            full_name: r.full_name.clone(),
            owner: r.owner.clone(),
            owned: self.is_owned(r),
            description: r.description.clone(),
            language: r.language.clone(),
            topics: r.topics.clone(),
            private: r.private,
            fork: r.fork,
            archived: r.archived,
            stars: r.stars,
            open_issues: r.open_issues,
            last,
            days,
            fresh: Freshness::from_days(days),
            commits: d.and_then(|d| d.commit_count),
            lines: d.and_then(|d| d.lines()),
            commits_4w: weekly[weekly.len() - 4..].iter().sum(),
            recent_weeks: weekly[weekly.len() - 26..].to_vec(),
            attention: stats::attention(r, d, now),
            ci: d.and_then(|d| d.ci.as_ref()).map(|c| c.state),
            html_url: r.html_url.clone(),
        }
    }

    pub fn derived(&mut self) -> Rc<Derived> {
        let now = Utc::now();
        let minute = now.timestamp() / 60;
        if let Some(d) = self.derived.as_ref().filter(|d| d.minute == minute) {
            return d.clone();
        }
        let mut all: Vec<Rc<RepoInfo>> = self.repos.iter().map(|r| Rc::new(self.info(r, now))).collect();
        sort(&mut all, SortKey::LastCommit, true);
        let counted_repos = self.counted();
        let ids: std::collections::HashSet<u64> = counted_repos.iter().map(|r| r.id).collect();
        let counted: Vec<Rc<RepoInfo>> = all.iter().filter(|r| ids.contains(&r.id)).cloned().collect();
        let d = Rc::new(Derived {
            minute,
            totals: stats::totals(counted_repos, &self.details, now),
            attention: counted.iter().filter(|r| r.needs_attention()).count(),
            failing: all.iter().filter(|r| r.failing()).count(),
            all,
            counted,
        });
        self.derived = Some(d.clone());
        self.visible = None;
        d
    }

    /// The repository list as shown: search, filter and sort applied.
    pub fn visible_repos(&mut self) -> Rc<Vec<Rc<RepoInfo>>> {
        let d = self.derived();
        let query = self.search.text().trim();
        let (filter, order) = (self.list.filter, (self.settings.sort, self.settings.sort_desc));
        if let Some(v) = self.visible.as_ref().filter(|v| v.query == query && v.filter == filter && v.sort == order) {
            return v.rows.clone();
        }
        let query = query.to_string();
        let mut rows: Vec<Rc<RepoInfo>> = d.all.iter().filter(|r| matches_filter(r, filter) && matches_search(r, &query)).cloned().collect();
        sort(&mut rows, order.0, order.1);
        let rows = Rc::new(rows);
        self.visible = Some(Visible { query, filter, sort: order, rows: rows.clone() });
        rows
    }
}
