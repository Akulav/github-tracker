//! GitHub REST API: the signed-in user, their repositories and per-repository statistics.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use reqwest::header::{HeaderMap, ACCEPT, ETAG, IF_NONE_MATCH, LINK};
use serde::{Deserialize, Serialize};

use super::httpcache::HttpCache;

const API: &str = "https://api.github.com";
const API_PREFIX: &str = "https://api.github.com/";

// ---------------------------------------------------------------------------------------------
// Models (also what the cache stores)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct User {
    pub login: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub public_repos: u64,
    #[serde(default)]
    pub followers: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repo {
    pub id: u64,
    pub name: String,
    pub full_name: String,
    pub owner: String,
    pub owner_avatar: String,
    pub private: bool,
    pub fork: bool,
    pub archived: bool,
    pub description: Option<String>,
    pub html_url: String,
    pub clone_url: String,
    pub language: Option<String>,
    pub stars: u64,
    pub forks: u64,
    pub open_issues: u64,
    /// Repository size in KB, as GitHub reports it.
    pub size_kb: u64,
    pub default_branch: String,
    pub pushed_at: Option<DateTime<Utc>>,
    pub created_at: Option<DateTime<Utc>>,
    pub topics: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Commit {
    pub sha: String,
    /// First line of the message.
    pub title: String,
    pub author: String,
    pub date: Option<DateTime<Utc>>,
    pub url: String,
}

/// A commit with its line changes, from the commit history.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CommitStat {
    pub sha: String,
    pub title: String,
    pub author: String,
    pub date: Option<DateTime<Utc>>,
    pub additions: u64,
    pub deletions: u64,
    /// Merge commits repeat the changes of the branch they merge.
    pub merge: bool,
    pub url: String,
}

impl CommitStat {
    /// Change in total lines this commit makes (merges count as zero).
    pub fn net(&self) -> i64 {
        if self.merge {
            0
        } else {
            self.additions as i64 - self.deletions as i64
        }
    }
}

/// Commit history of the default branch, newest first.
#[derive(Debug, Clone, Default)]
pub struct History {
    pub commits: Vec<CommitStat>,
    /// Every commit back to the first one is included.
    pub complete: bool,
    /// `pushed_at` of the repository when fetched; a change means refetch.
    pub seen_push: Option<DateTime<Utc>>,
}

/// Most commits read for the history (10 GraphQL pages).
pub const HISTORY_MAX: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Week {
    /// Unix timestamp of the week's Sunday.
    pub week: i64,
    pub total: u32,
    pub days: [u32; 7],
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Details {
    pub fetched_at: Option<DateTime<Utc>>,
    /// `pushed_at` of the repository when these details were fetched; a change means refetch.
    pub seen_push: Option<DateTime<Utc>>,
    pub empty: bool,
    pub commit_count: Option<u64>,
    pub last_commit: Option<Commit>,
    /// Bytes per language, largest first.
    pub languages: Vec<(String, u64)>,
    /// Last 52 weeks of commits on the default branch.
    pub weekly: Vec<Week>,
    /// (week, additions, deletions) for the whole history.
    pub code_frequency: Vec<(i64, i64, i64)>,
    /// GitHub is still computing statistics (HTTP 202); ask again shortly.
    pub stats_pending: bool,
    /// GitHub doesn't compute statistics for this repository (very large history).
    pub stats_unavailable: bool,
    /// Checks on the default branch's newest commit (GitHub Actions and other CI), if it has any.
    #[serde(default)]
    pub ci: Option<Ci>,
}

/// The combined state of the checks on a commit (GitHub's `statusCheckRollup`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CiState {
    Passing,
    Failing,
    Running,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ci {
    pub state: CiState,
    /// The commit's page on GitHub (its checks are listed there).
    pub url: String,
}

impl CiState {
    /// GitHub's StatusState: SUCCESS, FAILURE, ERROR, PENDING, EXPECTED.
    pub fn parse(s: &str) -> Option<CiState> {
        match s {
            "SUCCESS" => Some(CiState::Passing),
            "FAILURE" | "ERROR" => Some(CiState::Failing),
            "PENDING" | "EXPECTED" => Some(CiState::Running),
            _ => None,
        }
    }
}

impl Details {
    /// Net lines (additions − deletions over the whole history) when known.
    pub fn net_lines(&self) -> Option<u64> {
        if self.code_frequency.is_empty() {
            return None;
        }
        let net: i64 = self.code_frequency.iter().map(|(_, a, d)| a + d).sum();
        Some(net.max(0) as u64)
    }

    /// Lines of code: net lines from the history, or an estimate from language bytes.
    pub fn lines(&self) -> Option<(u64, bool)> {
        if let Some(n) = self.net_lines().filter(|n| *n > 0) {
            return Some((n, true));
        }
        let bytes: u64 = self.languages.iter().map(|(_, b)| b).sum();
        (bytes > 0).then_some((bytes / BYTES_PER_LINE, false))
    }
}

/// Average bytes per source line, used when GitHub has no line statistics.
pub const BYTES_PER_LINE: u64 = 38;

// ---------------------------------------------------------------------------------------------
// Wire formats
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct WireOwner {
    login: String,
    #[serde(default)]
    avatar_url: String,
}

#[derive(Deserialize)]
struct WireRepo {
    id: u64,
    name: String,
    full_name: String,
    owner: WireOwner,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    fork: bool,
    #[serde(default)]
    archived: bool,
    description: Option<String>,
    html_url: String,
    #[serde(default)]
    clone_url: String,
    language: Option<String>,
    #[serde(default)]
    stargazers_count: u64,
    #[serde(default)]
    forks_count: u64,
    #[serde(default)]
    open_issues_count: u64,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    default_branch: String,
    pushed_at: Option<DateTime<Utc>>,
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    topics: Vec<String>,
}

impl From<WireRepo> for Repo {
    fn from(w: WireRepo) -> Self {
        Repo {
            id: w.id,
            name: w.name,
            full_name: w.full_name,
            owner: w.owner.login,
            owner_avatar: w.owner.avatar_url,
            private: w.private,
            fork: w.fork,
            archived: w.archived,
            description: w.description.filter(|d| !d.trim().is_empty()),
            html_url: w.html_url,
            clone_url: w.clone_url,
            language: w.language,
            stars: w.stargazers_count,
            forks: w.forks_count,
            open_issues: w.open_issues_count,
            size_kb: w.size,
            default_branch: if w.default_branch.is_empty() { "main".into() } else { w.default_branch },
            pushed_at: w.pushed_at,
            created_at: w.created_at,
            topics: w.topics,
        }
    }
}

#[derive(Deserialize)]
struct WireSig {
    #[serde(default)]
    name: String,
    date: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct WireCommitInner {
    message: String,
    author: Option<WireSig>,
    committer: Option<WireSig>,
}

#[derive(Deserialize)]
struct WireLogin {
    login: String,
}

#[derive(Deserialize)]
struct WireCommit {
    sha: String,
    commit: WireCommitInner,
    author: Option<WireLogin>,
    #[serde(default)]
    html_url: String,
}

impl From<WireCommit> for Commit {
    fn from(w: WireCommit) -> Self {
        let date = w.commit.committer.as_ref().and_then(|c| c.date).or_else(|| w.commit.author.as_ref().and_then(|a| a.date));
        let author = w.author.map(|a| a.login).or_else(|| w.commit.author.map(|a| a.name)).unwrap_or_default();
        Commit { sha: w.sha, title: w.commit.message.lines().next().unwrap_or("").trim().to_string(), author, date, url: w.html_url }
    }
}

// GraphQL commit history.

const HISTORY_QUERY: &str = r#"query($owner: String!, $name: String!, $first: Int!, $after: String) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef { target { ... on Commit { history(first: $first, after: $after) {
      pageInfo { hasNextPage endCursor }
      nodes { oid messageHeadline committedDate additions deletions url parents { totalCount } author { name user { login } } }
    } } } }
  }
}"#;

#[derive(Deserialize)]
struct GqlResponse<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Vec<GqlError>,
}

#[derive(Deserialize)]
struct GqlError {
    message: String,
}

#[derive(Deserialize)]
struct HData {
    repository: Option<HRepo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HRepo {
    default_branch_ref: Option<HRef>,
}

#[derive(Deserialize)]
struct HRef {
    target: Option<HTarget>,
}

#[derive(Deserialize)]
struct HTarget {
    /// Absent when the branch points at something other than a commit.
    history: Option<HHistory>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HHistory {
    page_info: HPageInfo,
    nodes: Vec<HNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HPageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HNode {
    oid: String,
    #[serde(default)]
    message_headline: String,
    committed_date: Option<DateTime<Utc>>,
    #[serde(default)]
    additions: u64,
    #[serde(default)]
    deletions: u64,
    #[serde(default)]
    url: String,
    parents: Option<HCount>,
    author: Option<HAuthor>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HCount {
    total_count: u32,
}

#[derive(Deserialize)]
struct HAuthor {
    name: Option<String>,
    user: Option<WireLogin>,
}

impl From<HNode> for CommitStat {
    fn from(n: HNode) -> Self {
        let author = n.author.map(|a| a.user.map(|u| u.login).or(a.name).unwrap_or_default()).unwrap_or_default();
        CommitStat {
            sha: n.oid,
            title: n.message_headline.trim().to_string(),
            author,
            date: n.committed_date,
            additions: n.additions,
            deletions: n.deletions,
            merge: n.parents.is_some_and(|p| p.total_count > 1),
            url: n.url,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------------------------

/// Rate limit as last reported by GitHub (-1 = unknown).
#[derive(Debug)]
pub struct RateLimit {
    pub remaining: AtomicI64,
    pub limit: AtomicI64,
    pub reset: AtomicI64,
}

impl Default for RateLimit {
    fn default() -> Self {
        Self { remaining: AtomicI64::new(-1), limit: AtomicI64::new(-1), reset: AtomicI64::new(-1) }
    }
}

impl RateLimit {
    fn observe(&self, h: &HeaderMap) {
        let num = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
        if let Some(v) = num("x-ratelimit-remaining") {
            self.remaining.store(v, Ordering::Relaxed);
        }
        if let Some(v) = num("x-ratelimit-limit") {
            self.limit.store(v, Ordering::Relaxed);
        }
        if let Some(v) = num("x-ratelimit-reset") {
            self.reset.store(v, Ordering::Relaxed);
        }
    }
}

pub enum Fetched<T> {
    Ok(T, Option<String>),
    /// 202: GitHub is computing it.
    Pending,
    /// 204/409: empty repository; 422: not computed for huge repositories.
    Empty,
    NotFound,
}

pub struct Api {
    http: reqwest::Client,
    token: String,
    /// The REST limit (what the status bar shows).
    pub rate: Arc<RateLimit>,
    /// GraphQL counts against a limit of its own.
    graphql_rate: RateLimit,
    pub cache: Arc<HttpCache>,
}

/// The message of a refused token. Compared as a whole: a bare "401" could also be part of a
/// repository's name in some other error, and this one signs the user out.
const UNAUTHORIZED: &str = "GitHub rejected the token (401). Sign in again.";

/// Whether an error text says that GitHub refused the token.
pub fn is_unauthorized(error: &str) -> bool {
    error.contains(UNAUTHORIZED)
}

/// Whether an error text says that a rate limit was hit (going on would only hit it again).
pub fn is_rate_limited(error: &str) -> bool {
    error.contains("rate limit")
}

/// Longest wait for a rate limit to reset before giving up with a message instead.
const MAX_RATE_WAIT_S: i64 = 90;

/// What a refused request asks for: wait this long and try again (`None`: stop).
fn backoff(status: u16, headers: &HeaderMap, rate: &RateLimit, now: i64) -> Option<std::time::Duration> {
    if status != 403 && status != 429 {
        return None;
    }
    let num = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    // Secondary rate limit: GitHub says how long to wait.
    if let Some(s) = num("retry-after") {
        return (s <= MAX_RATE_WAIT_S).then(|| std::time::Duration::from_secs(s.max(1) as u64));
    }
    if rate.remaining.load(Ordering::Relaxed) == 0 {
        let wait = rate.reset.load(Ordering::Relaxed) - now + 1;
        // (a reset that already passed: try again right away)
        return (wait <= MAX_RATE_WAIT_S).then(|| std::time::Duration::from_secs(wait.max(1) as u64));
    }
    // A 429 without numbers is a secondary limit too: back off a minute.
    (status == 429).then(|| std::time::Duration::from_secs(60))
}

impl Api {
    pub fn new(http: reqwest::Client, token: String) -> Self {
        Self::with_cache(http, token, Arc::new(HttpCache::memory()))
    }

    pub fn with_cache(http: reqwest::Client, token: String, cache: Arc<HttpCache>) -> Self {
        Self { http, token, rate: Arc::new(RateLimit::default()), graphql_rate: RateLimit::default(), cache }
    }

    /// The same sign-in with another cache (after "Clear cache").
    pub fn with_new_cache(&self, cache: Arc<HttpCache>) -> Self {
        Self::with_cache(self.http.clone(), self.token.clone(), cache)
    }

    fn rate_message(rate: &RateLimit) -> String {
        let reset = rate.reset.load(Ordering::Relaxed);
        let at = DateTime::<Utc>::from_timestamp(reset, 0).map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string());
        format!("GitHub rate limit reached; it resets at {}", at.unwrap_or_else(|| "the top of the hour".into()))
    }

    /// Slow down when few requests are left this hour, so a big sync doesn't hit the wall.
    async fn pace(rate: &RateLimit) {
        let left = rate.remaining.load(Ordering::Relaxed);
        if (0..100).contains(&left) {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        }
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<Fetched<T>> {
        // URLs also come from `Link` headers; the token must never leave the API host.
        if !url.starts_with(API_PREFIX) {
            bail!("refusing to send the token to {}", redact(url));
        }
        let cached = self.cache.get(url);
        let mut attempt = 0u32;
        let mut waited = 0u32;
        Self::pace(&self.rate).await;
        let resp = loop {
            let mut req = self
                .http
                .get(url)
                .bearer_auth(&self.token)
                .header(ACCEPT, "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28");
            if let Some(c) = &cached {
                req = req.header(IF_NONE_MATCH, c.etag.as_str());
            }
            match req.send().await {
                Ok(r) if r.status().is_server_error() && attempt < 2 => {}
                Ok(r) => {
                    self.rate.observe(r.headers());
                    match backoff(r.status().as_u16(), r.headers(), &self.rate, Utc::now().timestamp()) {
                        Some(wait) if waited < 2 => {
                            waited += 1;
                            tokio::time::sleep(wait).await;
                            continue;
                        }
                        _ => break r,
                    }
                }
                Err(e) if attempt >= 2 => bail!("GET {}: {}", redact(url), redact(&e.to_string())),
                Err(_) => {}
            }
            attempt += 1;
            tokio::time::sleep(std::time::Duration::from_millis(600 * attempt as u64)).await;
        };
        let status = resp.status().as_u16();
        if status == 304 {
            if let Some(c) = cached {
                self.cache.hits.fetch_add(1, Ordering::Relaxed);
                let value = serde_json::from_str(&c.body).with_context(|| format!("unexpected cached answer for {}", redact(url)))?;
                return Ok(Fetched::Ok(value, c.link));
            }
        }
        self.cache.misses.fetch_add(1, Ordering::Relaxed);
        match status {
            202 => return Ok(Fetched::Pending),
            204 | 409 | 422 => return Ok(Fetched::Empty),
            404 => return Ok(Fetched::NotFound),
            401 => bail!(UNAUTHORIZED),
            403 | 429 if self.rate.remaining.load(Ordering::Relaxed) == 0 || resp.headers().contains_key("retry-after") => {
                bail!("{}", Self::rate_message(&self.rate))
            }
            _ => {}
        }
        let link = resp.headers().get(LINK).and_then(|v| v.to_str().ok()).map(str::to_string);
        let etag = resp.headers().get(ETAG).and_then(|v| v.to_str().ok()).map(str::to_string);
        let ok = resp.status().is_success();
        let text = resp.text().await.with_context(|| format!("GET {}", redact(url)))?;
        if status == 200 {
            if let Some(etag) = etag {
                self.cache.put(url, etag, text.clone(), link.clone());
            }
        }
        if !ok {
            let msg = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_string))
                .unwrap_or(text);
            bail!("GitHub returned {status} for {}: {}", redact(url), redact(&msg));
        }
        let value = serde_json::from_str(&text).with_context(|| format!("unexpected answer from {}", redact(url)))?;
        Ok(Fetched::Ok(value, link))
    }

    pub async fn user(&self) -> Result<User> {
        match self.get::<User>(&format!("{API}/user")).await? {
            Fetched::Ok(u, _) => Ok(u),
            _ => bail!("could not read your GitHub profile"),
        }
    }

    /// Every repository the user can see as owner, collaborator or organization member.
    pub async fn repos(&self) -> Result<Vec<Repo>> {
        let mut out = Vec::new();
        let mut url = Some(format!("{API}/user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member"));
        while let Some(u) = url.take() {
            match self.get::<Vec<WireRepo>>(&u).await? {
                Fetched::Ok(page, link) => {
                    out.extend(page.into_iter().map(Repo::from));
                    url = link.as_deref().and_then(|l| link_rel(l, "next"));
                }
                _ => break,
            }
            if out.len() > 5000 {
                break;
            }
        }
        // (a push while the pages are read can move a repository onto the next page: listed twice)
        let mut seen = std::collections::HashSet::new();
        out.retain(|r| seen.insert(r.id));
        Ok(out)
    }

    /// One GraphQL request. Returns `Err` with GitHub's messages when the query failed.
    async fn graphql<T: serde::de::DeserializeOwned>(&self, query: &str, variables: serde_json::Value) -> Result<Option<T>> {
        let body = serde_json::json!({ "query": query, "variables": variables });
        let rate = &self.graphql_rate;
        Self::pace(rate).await;
        let mut waited = 0;
        let resp = loop {
            let resp = self
                .http
                .post(format!("{API}/graphql"))
                .bearer_auth(&self.token)
                .json(&body)
                .send()
                .await
                .map_err(|e| anyhow::anyhow!("POST /graphql: {}", redact(&e.to_string())))?;
            rate.observe(resp.headers());
            match backoff(resp.status().as_u16(), resp.headers(), rate, Utc::now().timestamp()) {
                Some(wait) if waited < 2 => {
                    waited += 1;
                    tokio::time::sleep(wait).await;
                }
                Some(_) => bail!("{}", Self::rate_message(rate)),
                None => break resp,
            }
        };
        let status = resp.status().as_u16();
        if status == 401 {
            bail!(UNAUTHORIZED);
        }
        if matches!(status, 403 | 429) && (rate.remaining.load(Ordering::Relaxed) == 0 || resp.headers().contains_key("retry-after")) {
            bail!("{}", Self::rate_message(rate));
        }
        let text = resp.text().await.context("POST /graphql")?;
        if !(200..300).contains(&status) {
            bail!("GitHub returned {status} for a GraphQL query");
        }
        let r: GqlResponse<T> = serde_json::from_str(&text).context("unexpected answer from /graphql")?;
        if r.data.is_none() && !r.errors.is_empty() {
            bail!("{}", r.errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("; "));
        }
        Ok(r.data)
    }

    /// Up to [`HISTORY_MAX`] commits of the default branch with their line changes, newest first.
    pub async fn history(&self, repo: &Repo) -> Result<History> {
        let mut out = History { seen_push: repo.pushed_at, ..Default::default() };
        let mut after: Option<String> = None;
        // Large diffs can make GitHub time out; ask for fewer commits per page when that happens.
        let mut first = 100u32;
        while out.commits.len() < HISTORY_MAX {
            let vars = serde_json::json!({ "owner": repo.owner, "name": repo.name, "first": first, "after": after });
            let data = match self.graphql::<HData>(HISTORY_QUERY, vars).await {
                Ok(d) => d,
                Err(e) if first > 10 && !is_final(&e) => {
                    first /= 2;
                    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let Some(h) = data.and_then(|d| d.repository).and_then(|r| r.default_branch_ref).and_then(|b| b.target).and_then(|t| t.history) else {
                // Empty repository: no default branch yet.
                out.complete = true;
                break;
            };
            out.commits.extend(h.nodes.into_iter().map(CommitStat::from));
            match h.page_info.end_cursor.filter(|_| h.page_info.has_next_page) {
                Some(c) => after = Some(c),
                None => {
                    out.complete = true;
                    break;
                }
            }
        }
        out.commits.truncate(HISTORY_MAX);
        Ok(out)
    }

    /// Commit count, newest commit, languages and CI state of many repositories at once: one GraphQL
    /// query per [`BATCH`] repositories instead of two REST calls each. Repositories GitHub didn't
    /// answer for are left out of the map.
    ///
    /// A query GitHub gives up on (large repositories can time out) is asked again in halves, so one
    /// slow repository doesn't leave all the others without numbers. The second value says what
    /// still failed; `Err` is for a refused token or a rate limit, where asking on is pointless.
    pub async fn summaries(&self, repos: &[Repo]) -> Result<(HashMap<u64, Summary>, Vec<String>)> {
        let mut out = HashMap::new();
        let mut errors = Vec::new();
        let mut todo: Vec<&[Repo]> = repos.chunks(BATCH).rev().collect();
        while let Some(chunk) = todo.pop() {
            let (query, vars) = summary_query(chunk);
            let data: Option<serde_json::Map<String, serde_json::Value>> = match self.graphql(&query, vars).await {
                Ok(d) => d,
                Err(e) if is_final(&e) => return Err(e),
                Err(_) if chunk.len() > SMALLEST_BATCH => {
                    let (a, b) = chunk.split_at(chunk.len() / 2);
                    todo.extend([b, a]);
                    continue;
                }
                Err(e) => {
                    errors.push(format!("{} and {} more: {e:#}", chunk[0].full_name, chunk.len() - 1));
                    continue;
                }
            };
            for (i, repo) in chunk.iter().enumerate() {
                if let Some(v) = data.as_ref().and_then(|d| d.get(&format!("r{i}"))).filter(|v| !v.is_null()) {
                    if let Ok(w) = serde_json::from_value::<SRepo>(v.clone()) {
                        out.insert(repo.id, Summary::from(w));
                    }
                }
            }
        }
        Ok((out, errors))
    }

    /// Weekly statistics (REST only; conditional requests make repeats free), plus `summary` from
    /// [`Api::summaries`]. `prev` keeps what GitHub is still computing or didn't answer.
    pub async fn details(&self, repo: &Repo, summary: Option<&Summary>, prev: Option<&Details>) -> Result<Details> {
        let base = format!("{API}/repos/{}", repo.full_name);
        let (activity_url, freq_url) = (format!("{base}/stats/commit_activity"), format!("{base}/stats/code_frequency"));
        let (activity, freq) = tokio::join!(self.get::<Vec<Week>>(&activity_url), self.get::<Vec<(i64, i64, i64)>>(&freq_url));

        let mut d = Details { fetched_at: Some(Utc::now()), seen_push: repo.pushed_at, ..Default::default() };
        match (summary, prev) {
            (Some(s), _) => s.apply(&mut d),
            (None, Some(p)) => {
                d.commit_count = p.commit_count;
                d.last_commit = p.last_commit.clone();
                d.languages = p.languages.clone();
                d.ci = p.ci.clone();
                d.empty = p.empty;
            }
            (None, None) => {}
        }
        match activity? {
            Fetched::Ok(w, _) => d.weekly = w,
            Fetched::Pending => {
                d.stats_pending = true;
                d.weekly = prev.map(|p| p.weekly.clone()).unwrap_or_default();
            }
            Fetched::Empty => d.stats_unavailable = !d.empty,
            Fetched::NotFound => {}
        }
        match freq? {
            Fetched::Ok(f, _) => d.code_frequency = f,
            Fetched::Pending => {
                d.stats_pending = true;
                d.code_frequency = prev.map(|p| p.code_frequency.clone()).unwrap_or_default();
            }
            Fetched::Empty => d.stats_unavailable |= !d.empty,
            Fetched::NotFound => {}
        }
        Ok(d)
    }
}

/// Repositories per GraphQL summary query.
pub const BATCH: usize = 25;
/// A failing summary query is halved down to about this many repositories.
const SMALLEST_BATCH: usize = 6;

/// Errors that asking again (or for less) can't help with.
fn is_final(e: &anyhow::Error) -> bool {
    let msg = format!("{e:#}");
    is_unauthorized(&msg) || is_rate_limited(&msg)
}

/// What one GraphQL summary says about a repository.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub empty: bool,
    pub commit_count: Option<u64>,
    pub last_commit: Option<Commit>,
    pub languages: Vec<(String, u64)>,
    pub ci: Option<Ci>,
}

impl Summary {
    pub fn apply(&self, d: &mut Details) {
        d.empty = self.empty;
        d.commit_count = self.commit_count;
        d.last_commit = self.last_commit.clone();
        d.languages = self.languages.clone();
        d.ci = self.ci.clone();
    }
}

const SUMMARY_FIELDS: &str = "defaultBranchRef { target { ... on Commit { oid url messageHeadline committedDate \
author { name user { login } } statusCheckRollup { state } history(first: 0) { totalCount } } } } \
languages(first: 25, orderBy: {field: SIZE, direction: DESC}) { edges { size node { name } } }";

/// One query for many repositories, aliased r0, r1, ...; their names travel as variables (never
/// pasted into the query text).
pub fn summary_query(repos: &[Repo]) -> (String, serde_json::Value) {
    let mut params = Vec::new();
    let mut body = String::new();
    let mut vars = serde_json::Map::new();
    for (i, r) in repos.iter().enumerate() {
        params.push(format!("$o{i}: String!, $n{i}: String!"));
        body.push_str(&format!("r{i}: repository(owner: $o{i}, name: $n{i}) {{ {SUMMARY_FIELDS} }}\n"));
        vars.insert(format!("o{i}"), r.owner.clone().into());
        vars.insert(format!("n{i}"), r.name.clone().into());
    }
    (format!("query({}) {{\n{body}}}", params.join(", ")), serde_json::Value::Object(vars))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SRepo {
    default_branch_ref: Option<SRef>,
    languages: Option<SLangs>,
}

#[derive(Deserialize)]
struct SRef {
    target: Option<STarget>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct STarget {
    #[serde(default)]
    oid: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    message_headline: String,
    committed_date: Option<DateTime<Utc>>,
    author: Option<HAuthor>,
    status_check_rollup: Option<SRollup>,
    history: Option<SCount>,
}

#[derive(Deserialize)]
struct SRollup {
    state: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SCount {
    total_count: u64,
}

#[derive(Deserialize)]
struct SLangs {
    edges: Vec<SLangEdge>,
}

#[derive(Deserialize)]
struct SLangEdge {
    size: u64,
    node: SName,
}

#[derive(Deserialize)]
struct SName {
    name: String,
}

impl From<SRepo> for Summary {
    fn from(r: SRepo) -> Self {
        let languages = r.languages.map(|l| l.edges.into_iter().map(|e| (e.node.name, e.size)).collect()).unwrap_or_default();
        let mut s = Summary { languages, ..Default::default() };
        match r.default_branch_ref.and_then(|b| b.target) {
            None => {
                s.empty = true;
                s.commit_count = Some(0);
            }
            Some(t) => {
                s.commit_count = t.history.map(|h| h.total_count);
                s.ci = t.status_check_rollup.and_then(|r| CiState::parse(&r.state)).map(|state| Ci { state, url: t.url.clone() });
                let author = t.author.map(|a| a.user.map(|u| u.login).or(a.name).unwrap_or_default()).unwrap_or_default();
                s.last_commit = Some(Commit { sha: t.oid, title: t.message_headline.trim().to_string(), author, date: t.committed_date, url: t.url });
            }
        }
        s
    }
}

/// Mask anything that looks like a GitHub token (ghp_, gho_, ghu_, ghs_, ghr_, github_pat_) in a
/// text before it's shown or logged.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"].iter().filter_map(|p| rest.find(p)).min() {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let len = tail.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(tail.len());
        out.push_str("[token]");
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

/// URL of `rel` in a `Link` header.
pub fn link_rel(link: &str, rel: &str) -> Option<String> {
    link.split(',').find_map(|part| {
        let mut it = part.split(';');
        let url = it.next()?.trim().trim_start_matches('<').trim_end_matches('>');
        it.any(|p| p.trim() == format!("rel=\"{rel}\"")).then(|| url.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_header() {
        let l = r#"<https://api.github.com/repositories/1/commits?per_page=1&sha=main&page=2>; rel="next", <https://api.github.com/repositories/1/commits?per_page=1&sha=main&page=1234>; rel="last""#;
        assert_eq!(link_rel(l, "next").as_deref(), Some("https://api.github.com/repositories/1/commits?per_page=1&sha=main&page=2"));
        assert!(link_rel(l, "last").is_some_and(|u| u.ends_with("page=1234")));
        assert_eq!(link_rel(l, "prev"), None);
    }

    #[test]
    fn parses_repo_and_commit() {
        let r: WireRepo = serde_json::from_str(
            r#"{"id":7,"name":"x","full_name":"a/x","owner":{"login":"a","avatar_url":"u"},"private":true,"html_url":"h",
                "description":"  ","language":"Rust","stargazers_count":3,"default_branch":"dev","pushed_at":"2026-01-02T03:04:05Z"}"#,
        )
        .unwrap();
        let r = Repo::from(r);
        assert_eq!((r.owner.as_str(), r.default_branch.as_str(), r.stars), ("a", "dev", 3));
        assert!(r.description.is_none() && r.private && r.pushed_at.is_some());

        let c: WireCommit = serde_json::from_str(
            r#"{"sha":"abc","html_url":"h","author":null,"commit":{"message":"Fix it\n\nbody","author":{"name":"Ann","date":"2026-01-01T00:00:00Z"},"committer":{"name":"B","date":"2026-01-02T00:00:00Z"}}}"#,
        )
        .unwrap();
        let c = Commit::from(c);
        assert_eq!((c.title.as_str(), c.author.as_str()), ("Fix it", "Ann"));
        assert_eq!(c.date.unwrap().to_rfc3339(), "2026-01-02T00:00:00+00:00");
    }

    #[test]
    fn parses_history_page() {
        let json = r#"{"data":{"repository":{"defaultBranchRef":{"target":{"history":{
            "pageInfo":{"hasNextPage":false,"endCursor":"x"},
            "nodes":[
              {"oid":"b","messageHeadline":"Merge pull request #1","committedDate":"2026-01-02T00:00:00Z","additions":50,"deletions":5,"url":"u","parents":{"totalCount":2},"author":{"name":"Ann","user":null}},
              {"oid":"a","messageHeadline":"Add thing","committedDate":"2026-01-01T00:00:00Z","additions":50,"deletions":5,"url":"u","parents":{"totalCount":1},"author":{"name":"Ann","user":{"login":"ann"}}}
            ]}}}}}}"#;
        let r: GqlResponse<HData> = serde_json::from_str(json).unwrap();
        let h = r.data.unwrap().repository.unwrap().default_branch_ref.unwrap().target.unwrap().history.unwrap();
        let c: Vec<CommitStat> = h.nodes.into_iter().map(CommitStat::from).collect();
        assert!(c[0].merge && !c[1].merge);
        assert_eq!((c[0].author.as_str(), c[1].author.as_str()), ("Ann", "ann"));
        assert_eq!((c[0].net(), c[1].net()), (0, 45));
        // A branch pointing at a tag or tree has no history field.
        let t: HTarget = serde_json::from_str("{}").unwrap();
        assert!(t.history.is_none());
    }

    fn repo_named(n: &str) -> Repo {
        let w = serde_json::json!({"id": 1, "name": n, "full_name": format!("a/{n}"), "owner": {"login": "a"}, "html_url": "h"});
        Repo::from(serde_json::from_value::<WireRepo>(w).unwrap())
    }

    #[test]
    fn summary_batch() {
        let (q, v) = summary_query(&[repo_named("x"), repo_named("y\" injected { }")]);
        assert!(q.contains("r0: repository(owner: $o0, name: $n0)") && q.contains("r1:"));
        assert!(!q.contains("injected"), "names travel as variables, never in the query text");
        assert_eq!(v["n1"], "y\" injected { }");
        let s: SRepo = serde_json::from_value(serde_json::json!({
            "defaultBranchRef": {"target": {"oid": "abc", "url": "u", "messageHeadline": " Fix ", "committedDate": "2026-01-02T00:00:00Z",
                "author": {"name": "Ann", "user": {"login": "ann"}}, "statusCheckRollup": {"state": "FAILURE"}, "history": {"totalCount": 321}}},
            "languages": {"edges": [{"size": 900, "node": {"name": "Rust"}}, {"size": 10, "node": {"name": "Shell"}}]}
        }))
        .unwrap();
        let s = Summary::from(s);
        assert_eq!(s.commit_count, Some(321));
        assert_eq!(s.ci.as_ref().map(|c| c.state), Some(CiState::Failing));
        assert_eq!(s.last_commit.as_ref().map(|c| (c.title.as_str(), c.author.as_str())), Some(("Fix", "ann")));
        assert_eq!(s.languages[0], ("Rust".to_string(), 900));
        let empty = Summary::from(serde_json::from_value::<SRepo>(serde_json::json!({"defaultBranchRef": null, "languages": {"edges": []}})).unwrap());
        assert!(empty.empty && empty.commit_count == Some(0) && empty.ci.is_none());
        let no_ci: SRepo = serde_json::from_value(serde_json::json!({"defaultBranchRef": {"target": {"oid": "a", "statusCheckRollup": null, "history": {"totalCount": 1}}}, "languages": null})).unwrap();
        assert!(Summary::from(no_ci).ci.is_none());
    }

    #[test]
    fn tokens_never_shown() {
        let fake = ["gh", "p_", "ABCDEF0123456789abcdef0123456789abcd"].concat();
        assert_eq!(redact(&format!("error: Bearer {fake} refused")), "error: Bearer [token] refused");
        assert_eq!(redact("github_pat_11AA_bb then ghs_x"), "[token] then [token]");
        assert_eq!(redact("nothing here"), "nothing here");
    }

    #[test]
    fn only_a_refused_token_signs_out() {
        assert!(is_unauthorized(&format!("{:#}", anyhow::anyhow!(UNAUTHORIZED).context("sync"))));
        assert!(!is_unauthorized("GitHub returned 500 for https://api.github.com/repos/me/cs401-homework: oops"));
        assert!(is_final(&anyhow::anyhow!("GitHub rate limit reached; it resets at 12:00")));
        assert!(!is_final(&anyhow::anyhow!("GitHub returned 502 for a GraphQL query")));
    }

    #[test]
    fn rate_limit_backoff() {
        let rate = RateLimit::default();
        let mut h = HeaderMap::new();
        assert_eq!(backoff(200, &h, &rate, 0), None);
        h.insert("retry-after", "7".parse().unwrap());
        assert_eq!(backoff(403, &h, &rate, 0), Some(std::time::Duration::from_secs(7)));
        h.insert("retry-after", "3600".parse().unwrap());
        assert_eq!(backoff(429, &h, &rate, 0), None, "too long: stop and say when it resets");
        let h = HeaderMap::new();
        rate.remaining.store(0, Ordering::Relaxed);
        rate.reset.store(1030, Ordering::Relaxed);
        assert_eq!(backoff(403, &h, &rate, 1000), Some(std::time::Duration::from_secs(31)));
        rate.reset.store(9000, Ordering::Relaxed);
        assert_eq!(backoff(403, &h, &rate, 1000), None);
        rate.reset.store(900, Ordering::Relaxed);
        assert_eq!(backoff(403, &h, &rate, 1000), Some(std::time::Duration::from_secs(1)), "already reset");
    }

    #[test]
    fn lines_of_code() {
        let mut d = Details { code_frequency: vec![(0, 100, -20), (1, 50, -30)], ..Default::default() };
        assert_eq!(d.lines(), Some((100, true)));
        d.code_frequency.clear();
        d.languages = vec![("Rust".into(), 3800)];
        assert_eq!(d.lines(), Some((100, false)));
        d.languages.clear();
        assert_eq!(d.lines(), None);
    }
}
