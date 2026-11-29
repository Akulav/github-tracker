//! App state, event handling, navigation and the root view (sidebar + page + overlays).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use futures::StreamExt;
use gpui::{
    div, prelude::*, px, Context, FocusHandle, Image, ImageFormat, KeyDownEvent, ScrollHandle, UniformListScrollHandle,
    Window,
};

use super::theme::Theme;
use super::widgets::Field;
use crate::backend::auth::{self, DeviceCode};
use crate::backend::cache::Cache;
use crate::backend::demo;
use crate::backend::github::{Api, CiState, Details, History, Repo, User};
use crate::backend::httpcache::HttpCache;
use crate::backend::install::{self, Offer, StartupInfo};
use crate::backend::jobs::{self, Bus, Event};
use crate::backend::settings::Settings;
use crate::backend::stats::{self, Freshness};
use crate::backend::update::{self, UpdateInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Overview,
    Repos,
    Maintenance,
    Repo(u64),
    Settings,
}

pub struct Login {
    pub error: Option<String>,
    pub busy: bool,
    pub device: Option<DeviceCode>,
    pub device_started: Option<Instant>,
    pub cancel: Arc<AtomicBool>,
    /// `Some(token)` when a signed-in GitHub CLI was found.
    pub gh_token: Option<String>,
}

impl Default for Login {
    fn default() -> Self {
        Self { error: None, busy: false, device: None, device_started: None, cancel: Arc::new(AtomicBool::new(false)), gh_token: None }
    }
}

pub struct Session {
    pub api: Arc<Api>,
    pub user: User,
    pub id: u64,
}

pub enum Auth {
    SignedOut(Login),
    SignedIn(Session),
}

#[derive(Default)]
pub struct SyncState {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub error: Option<String>,
    pub errors: Vec<String>,
    pub cancel: Arc<AtomicBool>,
}

/// Lifecycle of a self-update.
#[derive(Debug, Clone)]
pub enum UpdateState {
    None,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading { info: UpdateInfo, done: u64, total: u64 },
    Ready { info: UpdateInfo, path: PathBuf },
    Failed { info: Option<UpdateInfo>, error: String },
}

impl UpdateState {
    pub fn info(&self) -> Option<&UpdateInfo> {
        match self {
            UpdateState::Available(i) | UpdateState::Downloading { info: i, .. } | UpdateState::Ready { info: i, .. } => Some(i),
            UpdateState::Failed { info, .. } => info.as_ref(),
            _ => None,
        }
    }
}

pub enum Loadable<T> {
    Loading,
    Ready(T),
    Failed(String),
}

pub enum AvatarSlot {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

pub struct Toast {
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    pub created: Instant,
    /// A repository the toast is about (click opens it).
    pub repo: Option<u64>,
}

/// Filter pills on the repositories page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Owned,
    Private,
    Public,
    Forks,
    Archived,
    Attention,
    FailingCi,
}

impl Filter {
    pub const ALL: [Filter; 8] =
        [Filter::All, Filter::Owned, Filter::Private, Filter::Public, Filter::Forks, Filter::Archived, Filter::Attention, Filter::FailingCi];
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Owned => "Mine",
            Filter::Private => "Private",
            Filter::Public => "Public",
            Filter::Forks => "Forks",
            Filter::Archived => "Archived",
            Filter::Attention => "Needs attention",
            Filter::FailingCi => "Failing CI",
        }
    }
}

pub struct ListState {
    pub filter: Filter,
    pub selected: usize,
    pub scroll: UniformListScrollHandle,
}

pub enum Confirm {
    SignOut,
    Uninstall { delete_data: bool },
    ClearCache,
}

/// Which text field has the keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FieldId {
    Search,
    Token,
    InstallDir,
}

pub struct App {
    pub rt: tokio::runtime::Runtime,
    pub bus: Bus,
    pub http: reqwest::Client,
    pub http_cache: Arc<HttpCache>,
    pub root: PathBuf,
    pub settings: Settings,
    settings_dirty: bool,
    pub skip_save: bool,

    pub install_offer: Offer,
    pub install_error: Option<String>,

    pub auth: Auth,
    next_session: u64,
    pub repos: Vec<Repo>,
    pub details: HashMap<u64, Details>,
    pub synced_at: Option<DateTime<Utc>>,
    pub sync: SyncState,
    /// Per-commit history of repositories opened this session.
    pub commit_history: HashMap<u64, Loadable<History>>,
    pub avatars: HashMap<String, AvatarSlot>,

    pub page: Page,
    history: Vec<Page>,
    pub list: ListState,
    pub page_scroll: ScrollHandle,

    pub update: UpdateState,
    pub show_update_dialog: bool,
    last_update_check: Instant,
    pub toasts: Vec<Toast>,
    pub confirm: Option<Confirm>,

    pub root_focus: FocusHandle,
    pub search: Field,
    pub token: Field,
    pub install_dir: Field,
    _tasks: Vec<gpui::Task<()>>,
}

impl App {
    pub fn new(startup: StartupInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().expect("tokio runtime");
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let bus = Bus::new(tx);
        let http = crate::backend::net::client();
        let root = install::data_root();
        let settings = Settings::load(&root);
        let install_dir = match &startup.offer {
            Offer::Install { suggested } => suggested.display().to_string(),
            _ => String::new(),
        };
        let root_focus = cx.focus_handle();
        window.focus(&root_focus);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();

        // Events from the background: awaited, so the window sleeps until one arrives.
        let events = cx.spawn(async move |this, cx| {
            while let Some(ev) = rx.next().await {
                if this.update(cx, |app, cx| app.handle_event(ev, cx)).is_err() {
                    break;
                }
            }
        });
        // "Synced 3 minutes ago", toasts that time out, saving settings: once a second is plenty, and only
        // redrawn when something shown changed.
        let ticker = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if this.update(cx, |app, cx| app.tick(cx)).is_err() {
                break;
            }
        });

        let http_cache = Arc::new(HttpCache::open(&root));
        let mut app = Self {
            rt,
            bus,
            http,
            http_cache,
            root,
            settings,
            settings_dirty: false,
            skip_save: false,
            install_offer: startup.offer.clone(),
            install_error: None,
            auth: Auth::SignedOut(Login::default()),
            next_session: 1,
            repos: Vec::new(),
            details: HashMap::new(),
            synced_at: None,
            sync: SyncState::default(),
            commit_history: HashMap::new(),
            avatars: HashMap::new(),
            page: Page::Overview,
            history: Vec::new(),
            list: ListState { filter: Filter::All, selected: 0, scroll: UniformListScrollHandle::new() },
            page_scroll: ScrollHandle::new(),
            update: UpdateState::None,
            show_update_dialog: false,
            last_update_check: Instant::now(),
            toasts: Vec::new(),
            confirm: None,
            root_focus,
            search: Field::new(cx, "Search repositories, descriptions, languages…", false),
            token: Field::new(cx, "ghp_… or github_pat_…", true),
            install_dir: Field::with_text(cx, install_dir, ""),
            _tasks: vec![events, ticker],
        };
        if let Some(from) = &startup.updated_from {
            app.toast(ToastKind::Success, format!("Updated to {}", update::CURRENT_VERSION), format!("from version {from}. Enjoy!"));
        } else if startup.installed {
            app.toast(ToastKind::Success, "Installed", "Akulav Tracker is ready. Sign in to see your repositories.");
        }
        if app.install_offer == Offer::None {
            app.start_normally();
        }
        // (development aid for screenshots: AKULAV_START_PAGE=repos|maintenance|settings|repo)
        match std::env::var("AKULAV_START_PAGE").as_deref() {
            Ok("repos") => app.page = Page::Repos,
            Ok("maintenance") => app.page = Page::Maintenance,
            Ok("settings") => app.page = Page::Settings,
            Ok("repo") => {
                if let Some(id) = app.repos.first().map(|r| r.id) {
                    app.open_repo(id);
                }
            }
            _ => {}
        }
        app
    }

    /// After the (Linux/macOS) install screen, or right away.
    pub fn start_normally(&mut self) {
        if self.settings.auto_check_updates {
            self.check_updates(false);
        }
        if demo::enabled() {
            let cache = demo::cache(Utc::now());
            let user = cache.user.clone();
            self.apply_cache(cache);
            self.enter_session("demo".into(), user, false);
            self.toast(ToastKind::Info, "Demo mode", "Made-up repositories; nothing is read from GitHub.");
            return;
        }
        match auth::store::load(&self.root) {
            Some(token) => match Cache::load(&self.root, None) {
                // Show the last sync at once; the sync that follows also checks the token.
                Some(cache) => {
                    let user = cache.user.clone();
                    self.apply_cache(cache);
                    self.enter_session(token, user, self.settings.sync_on_start);
                }
                None => {
                    self.auth = Auth::SignedOut(Login { busy: true, ..Default::default() });
                    jobs::sign_in_with_token(self.rt.handle(), self.bus.clone(), self.http.clone(), token);
                }
            },
            None => self.probe_gh_cli(),
        }
    }

    pub fn probe_gh_cli(&mut self) {
        let bus = self.bus.clone();
        self.rt.spawn_blocking(move || {
            if let Some(t) = auth::gh_cli_token() {
                bus.send(Event::GhCliToken(t));
            }
        });
    }

    fn apply_cache(&mut self, cache: Cache) {
        self.repos = cache.repos;
        self.details = cache.details;
        self.synced_at = cache.synced_at;
    }

    fn enter_session(&mut self, token: String, user: User, sync: bool) {
        let id = self.next_session;
        self.next_session += 1;
        let api = Arc::new(Api::with_cache(self.http.clone(), token, self.http_cache.clone()));
        self.auth = Auth::SignedIn(Session { api, user, id });
        self.page = Page::Overview;
        self.history.clear();
        if sync || self.repos.is_empty() {
            self.start_sync(false);
        }
    }

    pub fn session(&self) -> Option<&Session> {
        match &self.auth {
            Auth::SignedIn(s) => Some(s),
            _ => None,
        }
    }

    pub fn login_state(&self) -> Option<&Login> {
        match &self.auth {
            Auth::SignedOut(l) => Some(l),
            _ => None,
        }
    }

    pub fn login_mut(&mut self) -> Option<&mut Login> {
        match &mut self.auth {
            Auth::SignedOut(l) => Some(l),
            _ => None,
        }
    }

    pub fn start_sync(&mut self, force: bool) {
        let Some(s) = self.session() else { return };
        if self.sync.running || demo::enabled() {
            return;
        }
        let (api, id) = (s.api.clone(), s.id);
        self.sync = SyncState { running: true, cancel: Arc::new(AtomicBool::new(false)), ..Default::default() };
        jobs::sync(self.rt.handle(), self.bus.clone(), api, id, self.details.clone(), force, self.sync.cancel.clone());
    }

    pub fn sign_out(&mut self) {
        self.sync.cancel.store(true, Ordering::Relaxed);
        self.sync = SyncState::default();
        if !demo::enabled() {
            auth::store::clear(&self.root);
            Cache::clear(&self.root);
            HttpCache::clear(&self.root);
        }
        self.repos.clear();
        self.details.clear();
        self.commit_history.clear();
        self.synced_at = None;
        self.auth = Auth::SignedOut(Login::default());
        self.page = Page::Overview;
        self.history.clear();
        self.probe_gh_cli();
        self.toast(ToastKind::Info, "Signed out", "Your token and cached data were removed from this computer.");
    }

    pub fn clear_cache(&mut self) {
        Cache::clear(&self.root);
        HttpCache::clear(&self.root);
        self.http_cache = Arc::new(HttpCache::open(&self.root));
        self.details.clear();
        self.commit_history.clear();
        self.synced_at = None;
        // (the session's client keeps the old in-memory cache; the forced sync asks for everything again)
        self.start_sync(true);
        self.toast(ToastKind::Info, "Cache cleared", "Everything is read from GitHub again.");
    }

    fn save_cache(&self) {
        let Some(s) = self.session() else { return };
        if demo::enabled() {
            return;
        }
        let cache = Cache { format: 0, user: s.user.clone(), repos: self.repos.clone(), details: self.details.clone(), synced_at: self.synced_at };
        let root = self.root.clone();
        // (written off the window's thread: a few hundred KB of JSON)
        self.rt.spawn_blocking(move || {
            if let Err(e) = cache.save(&root) {
                eprintln!("could not save the cache: {e}");
            }
        });
    }

    pub fn mark_dirty(&mut self) {
        self.settings_dirty = true;
    }

    pub fn save_settings_now(&mut self) {
        self.settings_dirty = false;
        if let Err(e) = self.settings.save(&self.root) {
            eprintln!("could not save settings: {e}");
        }
    }

    pub fn check_updates(&mut self, manual: bool) {
        if matches!(self.update, UpdateState::Downloading { .. } | UpdateState::Ready { .. } | UpdateState::Checking) {
            return;
        }
        if manual {
            self.update = UpdateState::Checking;
        }
        self.last_update_check = Instant::now();
        jobs::check_update(self.rt.handle(), self.bus.clone(), self.http.clone(), manual);
    }

    pub fn start_update_download(&mut self, info: UpdateInfo) {
        self.update = UpdateState::Downloading { info: info.clone(), done: 0, total: 0 };
        jobs::download_update(self.rt.handle(), self.bus.clone(), self.http.clone(), info);
    }

    pub fn toast(&mut self, kind: ToastKind, title: impl Into<String>, body: impl Into<String>) {
        let body = crate::backend::github::redact(&body.into());
        self.toasts.push(Toast { kind, title: title.into(), body, created: Instant::now(), repo: None });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Data helpers
    // -----------------------------------------------------------------------------------------

    pub fn login(&self) -> &str {
        self.session().map(|s| s.user.login.as_str()).unwrap_or("")
    }

    pub fn is_owned(&self, r: &Repo) -> bool {
        r.owner.eq_ignore_ascii_case(self.login())
    }

    /// Repositories counted in the overview and maintenance pages (per the settings).
    pub fn counted(&self) -> Vec<&Repo> {
        self.repos
            .iter()
            .filter(|r| self.settings.include_forks || !r.fork)
            .filter(|r| self.settings.include_archived || !r.archived)
            .filter(|r| !self.settings.only_owned || self.is_owned(r))
            .collect()
    }

    pub fn repo(&self, id: u64) -> Option<&Repo> {
        self.repos.iter().find(|r| r.id == id)
    }

    pub fn attention_count(&self) -> usize {
        let now = Utc::now();
        self.counted()
            .into_iter()
            .filter(|r| !r.archived && matches!(stats::freshness(r, self.details.get(&r.id), now), Freshness::Stale | Freshness::Dormant))
            .count()
    }

    /// Repositories whose default branch's newest commit has failing checks.
    pub fn failing(&self) -> Vec<&Repo> {
        self.repos
            .iter()
            .filter(|r| !r.archived && self.details.get(&r.id).and_then(|d| d.ci.as_ref()).is_some_and(|c| c.state == CiState::Failing))
            .collect()
    }

    /// Avatar image for `url`, fetched on first use.
    pub fn avatar(&mut self, url: &str) -> Option<Arc<Image>> {
        if url.is_empty() {
            return None;
        }
        match self.avatars.get(url) {
            Some(AvatarSlot::Ready(i)) => Some(i.clone()),
            Some(_) => None,
            None => {
                self.avatars.insert(url.to_string(), AvatarSlot::Loading);
                jobs::avatar(self.rt.handle(), self.bus.clone(), self.http.clone(), url.to_string(), self.root.join("avatars"));
                None
            }
        }
    }

    pub fn open_repo(&mut self, id: u64) {
        self.go(Page::Repo(id));
        let pushed = self.repo(id).and_then(|r| r.pushed_at);
        let fresh = match self.commit_history.get(&id) {
            Some(Loadable::Loading) => true,
            Some(Loadable::Ready(h)) => h.seen_push == pushed,
            _ => false,
        };
        if !fresh {
            self.load_history(id);
        }
    }

    pub fn load_history(&mut self, id: u64) {
        let (Some(s), Some(r)) = (self.session(), self.repo(id)) else {
            return;
        };
        let (api, session, r) = (s.api.clone(), s.id, r.clone());
        if demo::enabled() {
            self.commit_history.insert(id, Loadable::Ready(demo::history(&r)));
            return;
        }
        self.commit_history.insert(id, Loadable::Loading);
        jobs::history(self.rt.handle(), self.bus.clone(), api, session, r);
    }

    pub fn go(&mut self, page: Page) {
        if self.page != page {
            self.history.push(self.page);
            if self.history.len() > 50 {
                self.history.remove(0);
            }
            self.page = page;
            self.page_scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
    }

    pub fn back(&mut self) {
        if let Some(p) = self.history.pop() {
            self.page = p;
        } else if matches!(self.page, Page::Repo(_)) {
            self.page = Page::Repos;
        }
    }

    // -----------------------------------------------------------------------------------------
    // Events
    // -----------------------------------------------------------------------------------------

    fn tick(&mut self, cx: &mut Context<Self>) {
        let before = self.toasts.len();
        self.toasts.retain(|t| t.created.elapsed() < Duration::from_secs(if t.kind == ToastKind::Error { 9 } else { 5 }));
        if self.settings_dirty && !self.skip_save {
            self.save_settings_now();
        }
        if self.session().is_some() && self.settings.auto_check_updates && self.last_update_check.elapsed() > Duration::from_secs(3 * 3600) {
            self.check_updates(false);
        }
        // (redraw: a toast went, or the "synced … ago" line may read differently each minute)
        let minute = chrono::Utc::now().timestamp() % 60 == 0;
        if before != self.toasts.len() || minute {
            cx.notify();
        }
    }

    fn handle_event(&mut self, ev: Event, cx: &mut Context<Self>) {
        let current = self.session().map(|s| s.id);
        match ev {
            Event::GhCliToken(t) => {
                if let Some(l) = self.login_mut() {
                    l.gh_token = Some(t);
                }
            }
            Event::DeviceCode(dc) => {
                if let Some(l) = self.login_mut() {
                    l.device = Some(dc);
                    l.device_started = Some(Instant::now());
                }
            }
            Event::SignedIn { token, user } => {
                if self.session().is_some() {
                    return;
                }
                if let Err(e) = auth::store::save(&self.root, &token) {
                    self.toast(ToastKind::Warning, "Couldn't save your sign-in", format!("You'll need to sign in again next time ({e:#})."));
                }
                match Cache::load(&self.root, Some(&user.login)) {
                    Some(c) => self.apply_cache(c),
                    None => {
                        self.repos.clear();
                        self.details.clear();
                        self.synced_at = None;
                    }
                }
                self.token.text.clear();
                let name = user.name.clone().unwrap_or_else(|| user.login.clone());
                self.enter_session(token, user, true);
                self.toast(ToastKind::Success, format!("Welcome, {name}"), "Fetching your repositories…");
            }
            Event::SignInFailed(e) => {
                if let Some(l) = self.login_mut() {
                    l.busy = false;
                    l.device = None;
                    l.error = Some(crate::backend::github::redact(&e));
                }
            }
            Event::Repos { session, repos } if Some(session) == current => {
                let ids: std::collections::HashSet<u64> = repos.iter().map(|r| r.id).collect();
                self.details.retain(|id, _| ids.contains(id));
                self.repos = repos;
            }
            Event::Details { session, id, details } if Some(session) == current => {
                // A repository whose checks just turned red: say so (once per change).
                let was = self.details.get(&id).and_then(|d| d.ci.as_ref()).map(|c| c.state);
                let now = details.ci.as_ref().map(|c| c.state);
                if self.settings.ci_alerts && now == Some(CiState::Failing) && was.is_some_and(|w| w != CiState::Failing) {
                    if let Some(r) = self.repo(id) {
                        let name = r.full_name.clone();
                        self.toasts.push(Toast {
                            kind: ToastKind::Error,
                            title: "CI is failing".into(),
                            body: format!("{name}: the newest commit's checks failed. Click to open it."),
                            created: Instant::now(),
                            repo: Some(id),
                        });
                    }
                }
                self.details.insert(id, details);
            }
            Event::SyncProgress { session, done, total } if Some(session) == current => {
                self.sync.done = done;
                self.sync.total = total;
            }
            Event::SyncDone { session, errors } if Some(session) == current => {
                self.sync.running = false;
                self.synced_at = Some(Utc::now());
                if !errors.is_empty() {
                    self.toast(ToastKind::Warning, format!("{} repositories could not be read", errors.len()), errors[0].clone());
                }
                self.sync.errors = errors;
                self.save_cache();
            }
            Event::SyncFailed { session, error } if Some(session) == current => {
                self.sync.running = false;
                if error.contains("401") {
                    self.sign_out();
                    if let Some(l) = self.login_mut() {
                        l.error = Some("Your GitHub sign-in expired or was revoked. Sign in again.".into());
                    }
                } else {
                    // Keep what was read before the failure (the sync time stays as it was).
                    self.save_cache();
                    self.toast(ToastKind::Error, "Sync failed", error.clone());
                    self.sync.error = Some(error);
                }
            }
            Event::History { session, id, result } if Some(session) == current => {
                self.commit_history.insert(
                    id,
                    match result {
                        Ok(c) => Loadable::Ready(c),
                        Err(e) => Loadable::Failed(e),
                    },
                );
            }
            Event::Avatar { url, bytes } => {
                let slot = bytes
                    .map(|b| {
                        let fmt = if b.starts_with(&[0x89, b'P', b'N', b'G']) { ImageFormat::Png } else { ImageFormat::Jpeg };
                        AvatarSlot::Ready(Arc::new(Image::from_bytes(fmt, b)))
                    })
                    .unwrap_or(AvatarSlot::Failed);
                self.avatars.insert(url, slot);
            }
            Event::UpdateChecked { manual, result } => match result {
                Ok(Some(info)) => {
                    if !matches!(&self.update, UpdateState::Available(i) if i.version == info.version) {
                        self.toast(ToastKind::Info, format!("Version {} is available", info.version), "Update in one click from the sidebar.");
                    }
                    self.update = UpdateState::Available(info);
                    if manual {
                        self.show_update_dialog = true;
                    }
                }
                Ok(None) => {
                    if manual || matches!(self.update, UpdateState::Checking) {
                        self.update = UpdateState::UpToDate;
                    }
                }
                Err(e) => {
                    if manual {
                        self.update = UpdateState::Failed { info: None, error: e };
                    }
                }
            },
            Event::UpdateProgress { done, total } => {
                if let UpdateState::Downloading { done: d, total: t, .. } = &mut self.update {
                    *d = done;
                    *t = total;
                }
            }
            Event::UpdateReady(path) => {
                if let Some(info) = self.update.info().cloned() {
                    self.update = UpdateState::Ready { info, path };
                    self.show_update_dialog = true;
                }
            }
            Event::UpdateFailed(error) => {
                let info = self.update.info().cloned();
                self.update = UpdateState::Failed { info, error };
            }
            // Events from an older session (signed out meanwhile).
            _ => return,
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------------------------
    // Keyboard
    // -----------------------------------------------------------------------------------------

    pub fn focused_field(&self, window: &Window) -> Option<FieldId> {
        if self.search.focus.is_focused(window) {
            Some(FieldId::Search)
        } else if self.token.focus.is_focused(window) {
            Some(FieldId::Token)
        } else if self.install_dir.focus.is_focused(window) {
            Some(FieldId::InstallDir)
        } else {
            None
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let cmd = k.modifiers.control || k.modifiers.platform;
        let field = self.focused_field(window);
        if let Some(f) = field {
            let target = match f {
                FieldId::Search => &mut self.search,
                FieldId::Token => &mut self.token,
                FieldId::InstallDir => &mut self.install_dir,
            };
            let paste = if cmd && k.key == "v" { cx.read_from_clipboard().and_then(|c| c.text()) } else { None };
            if target.key(k, paste) {
                if f == FieldId::Search {
                    self.list.selected = 0;
                }
                cx.notify();
                return;
            }
            match k.key.as_str() {
                "enter" if f == FieldId::Token => return self.sign_in_with_pasted(cx),
                "escape" => {
                    window.focus(&self.root_focus);
                    cx.notify();
                    return;
                }
                "down" | "up" | "enter" | "pagedown" | "pageup" if f == FieldId::Search => {}
                _ => return,
            }
        }
        if self.confirm.is_some() || self.show_update_dialog {
            if k.key == "escape" {
                self.confirm = None;
                self.show_update_dialog = false;
                cx.notify();
            }
            return;
        }
        if self.session().is_none() {
            return;
        }
        match (cmd, k.modifiers.alt, k.key.as_str()) {
            (true, _, "1") => self.go(Page::Overview),
            (true, _, "2") => self.go(Page::Repos),
            (true, _, "3") => self.go(Page::Maintenance),
            (true, _, "4") => self.go(Page::Settings),
            (true, _, "f") | (true, _, "k") => {
                self.go(Page::Repos);
                window.focus(&self.search.focus);
            }
            (false, false, "/") if field.is_none() => {
                self.go(Page::Repos);
                window.focus(&self.search.focus);
            }
            (false, false, "pagedown") if self.page == Page::Repos => {
                self.list.selected += 10;
                self.list.scroll.scroll_to_item(self.list.selected, gpui::ScrollStrategy::Center);
            }
            (false, false, "pageup") if self.page == Page::Repos => {
                self.list.selected = self.list.selected.saturating_sub(10);
                self.list.scroll.scroll_to_item(self.list.selected, gpui::ScrollStrategy::Center);
            }
            (true, _, "r") => self.start_sync(k.modifiers.shift),
            (false, _, "f5") => self.start_sync(k.modifiers.shift),
            (_, true, "left") => self.back(),
            (false, false, "backspace") | (false, false, "escape") if field.is_none() => self.back(),
            (false, false, "down") if self.page == Page::Repos => {
                self.list.selected += 1;
                self.list.scroll.scroll_to_item(self.list.selected, gpui::ScrollStrategy::Center);
            }
            (false, false, "up") if self.page == Page::Repos => {
                self.list.selected = self.list.selected.saturating_sub(1);
                self.list.scroll.scroll_to_item(self.list.selected, gpui::ScrollStrategy::Center);
            }
            (false, false, "enter") if self.page == Page::Repos => {
                if let Some(id) = self.visible_repos().get(self.list.selected).map(|r| r.id) {
                    self.open_repo(id);
                }
            }
            (false, false, "o") if field.is_none() => {
                if let Page::Repo(id) = self.page {
                    if let Some(r) = self.repo(id) {
                        super::widgets::open_url(&r.html_url);
                    }
                }
            }
            _ => return,
        }
        cx.notify();
    }

    pub fn sign_in_with_pasted(&mut self, cx: &mut Context<Self>) {
        let t = self.token.text.trim().to_string();
        if !auth::looks_like_token(&t) {
            if let Some(l) = self.login_mut() {
                l.error = Some("That doesn't look like a GitHub token (they start with ghp_ or github_pat_).".into());
            }
        } else if let Some(l) = self.login_mut() {
            l.busy = true;
            l.error = None;
            jobs::sign_in_with_token(self.rt.handle(), self.bus.clone(), self.http.clone(), t);
        }
        cx.notify();
    }

    pub fn on_close(&mut self) {
        self.sync.cancel.store(true, Ordering::Relaxed);
        if let Some(l) = self.login_mut() {
            l.cancel.store(true, Ordering::Relaxed);
        }
        if self.settings_dirty && !self.skip_save {
            self.save_settings_now();
        }
    }
}

impl Render for App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::for_appearance(window.appearance());
        let body = if self.install_offer != Offer::None {
            self.install_screen(t, window, cx).into_any_element()
        } else if self.session().is_none() {
            self.login_page(t, window, cx).into_any_element()
        } else {
            let page = match self.page {
                Page::Overview => self.overview_page(t, window, cx),
                Page::Repos => self.repos_page(t, window, cx),
                Page::Maintenance => self.maintenance_page(t, window, cx),
                Page::Repo(id) => self.repo_page(id, t, window, cx),
                Page::Settings => self.settings_page(t, window, cx),
            };
            div().size_full().flex().child(self.sidebar(t, window, cx)).child(div().flex_1().h_full().min_w(px(0.)).child(page)).into_any_element()
        };
        div()
            .id("root")
            .track_focus(&self.root_focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .relative()
            .bg(t.bg)
            .font_family(super::theme::FONT)
            .text_color(t.text)
            .text_size(px(13.5))
            .child(body)
            .children(self.overlays(t, window, cx))
    }
}
