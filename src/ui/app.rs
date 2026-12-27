//! App state, event handling, navigation, keys and the root view (sidebar + page + status bar + overlays).

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use futures::StreamExt;
use gpui::{
    div, prelude::*, px, Context, FocusHandle, Image, ImageFormat, KeyDownEvent, MouseButton, NavigationDirection, Pixels, Point,
    ScrollHandle, ScrollStrategy, UniformListScrollHandle, Window,
};

use super::derive::{Derived, Visible};
use super::palette::Palette;
use super::theme::Theme;
use super::widgets::{Edit, Field};
use crate::backend::auth::{self, DeviceCode};
use crate::backend::cache::Cache;
use crate::backend::demo;
use crate::backend::github::{is_unauthorized, redact, Api, CiState, Details, History, Repo, User};
use crate::backend::httpcache::HttpCache;
use crate::backend::install::{self, Offer, StartupInfo};
use crate::backend::jobs::{self, Bus, Event};
use crate::backend::settings::Settings;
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
    /// The saved sign-in, when it couldn't be checked (no network): offered again.
    pub stored: Option<String>,
}

impl Default for Login {
    fn default() -> Self {
        Self { error: None, busy: false, device: None, device_started: None, cancel: Arc::new(AtomicBool::new(false)), gh_token: None, stored: None }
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
            Filter::Attention => "Attention",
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
    Palette,
}

/// Toasts on screen at once; the oldest makes room.
const MAX_TOASTS: usize = 4;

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
    /// Computed from the fields above when needed (see `derive.rs`); `touch()` after changing them.
    pub derived: Option<Rc<Derived>>,
    pub visible: Option<Visible>,
    /// Per-commit history of repositories opened this session.
    pub commit_history: HashMap<u64, Loadable<History>>,
    pub avatars: HashMap<String, AvatarSlot>,

    pub page: Page,
    /// Where Back goes, and how far that page was scrolled.
    history: Vec<(Page, Point<Pixels>)>,
    pub list: ListState,
    pub page_scroll: ScrollHandle,

    pub update: UpdateState,
    pub show_update_dialog: bool,
    last_update_check: Instant,
    pub toasts: Vec<Toast>,
    pub confirm: Option<Confirm>,
    pub palette: Option<Palette>,
    minute: i64,

    pub root_focus: FocusHandle,
    pub search: Field,
    pub token: Field,
    pub install_dir: Field,
    pub palette_field: Field,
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
            derived: None,
            visible: None,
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
            palette: None,
            minute: Utc::now().timestamp() / 60,
            root_focus,
            search: Field::new(cx, "Filter by name, description, topic, language", false),
            token: Field::new(cx, "ghp_… or github_pat_…", true),
            install_dir: Field::with_text(cx, install_dir, ""),
            palette_field: Field::new(cx, "Jump to a repository or run a command", false),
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
        // (development aid for screenshots: AKULAV_START_PAGE=repos|maintenance|settings|repo, AKULAV_START_PALETTE=1)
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
        if std::env::var_os("AKULAV_START_PALETTE").is_some() {
            app.open_palette(window);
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
                None => self.sign_in_with_stored(token),
            },
            None => self.probe_gh_cli(),
        }
    }

    /// Sign in with the token from the keychain (again: the first time there was no network).
    pub fn sign_in_with_stored(&mut self, token: String) {
        self.auth = Auth::SignedOut(Login { busy: true, stored: Some(token.clone()), ..Default::default() });
        jobs::sign_in_with_token(self.rt.handle(), self.bus.clone(), self.http.clone(), token);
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
        self.touch();
    }

    fn enter_session(&mut self, token: String, user: User, sync: bool) {
        let id = self.next_session;
        self.next_session += 1;
        let api = Arc::new(Api::with_cache(self.http.clone(), token, self.http_cache.clone()));
        self.auth = Auth::SignedIn(Session { api, user, id });
        self.page = Page::Overview;
        self.history.clear();
        self.touch();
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

    /// Forget the answers kept for conditional requests, on disk and in a sync that is still running.
    fn drop_http_cache(&mut self) {
        self.http_cache.retire();
        self.http_cache = Arc::new(HttpCache::open(&self.root));
    }

    pub fn sign_out(&mut self) {
        self.sync.cancel.store(true, Ordering::Relaxed);
        self.sync = SyncState::default();
        if !demo::enabled() {
            auth::store::clear(&self.root);
            Cache::clear(&self.root);
            self.drop_http_cache();
        }
        self.repos.clear();
        self.details.clear();
        self.commit_history.clear();
        self.synced_at = None;
        self.auth = Auth::SignedOut(Login::default());
        self.page = Page::Overview;
        self.history.clear();
        self.search.clear();
        self.list.filter = Filter::All;
        self.list.selected = 0;
        self.palette = None;
        self.touch();
        self.probe_gh_cli();
        let body = if demo::enabled() { "Demo mode: nothing was removed." } else { "Your token and cached data were removed from this computer." };
        self.toast(ToastKind::Info, "Signed out", body);
    }

    pub fn clear_cache(&mut self) {
        if demo::enabled() {
            self.toast(ToastKind::Info, "Demo mode", "There is no cache to clear.");
            return;
        }
        let Auth::SignedIn(s) = &self.auth else { return };
        // A sync that is still running started from the old data: stop it, and take a new session
        // number so that what it still reports is ignored.
        self.sync.cancel.store(true, Ordering::Relaxed);
        self.sync = SyncState::default();
        let (old, user) = (s.api.clone(), s.user.clone());
        Cache::clear(&self.root);
        self.drop_http_cache();
        let id = self.next_session;
        self.next_session += 1;
        self.auth = Auth::SignedIn(Session { api: Arc::new(old.with_new_cache(self.http_cache.clone())), user, id });
        self.details.clear();
        self.commit_history.clear();
        self.synced_at = None;
        self.touch();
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

    /// A setting changed: saved within a second, and the numbers may count other repositories now.
    pub fn mark_dirty(&mut self) {
        self.settings_dirty = true;
        self.touch();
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
        self.push_toast(kind, title.into(), body.into(), None);
    }

    fn push_toast(&mut self, kind: ToastKind, title: String, body: String, repo: Option<u64>) {
        self.toasts.push(Toast { kind, title, body: redact(&body), created: Instant::now(), repo });
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
    }

    /// Whether the update dialog is on screen (it needs an update to talk about).
    fn update_dialog_open(&self) -> bool {
        self.show_update_dialog && self.update.info().is_some()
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
    }

    /// Read a repository's commits unless the ones at hand are of its newest push.
    fn ensure_history(&mut self, id: u64) {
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
        // (an older history stays on screen until the new one is here)
        if !matches!(self.commit_history.get(&id), Some(Loadable::Ready(_))) {
            self.commit_history.insert(id, Loadable::Loading);
        }
        jobs::history(self.rt.handle(), self.bus.clone(), api, session, r);
    }

    pub fn go(&mut self, page: Page) {
        if self.page != page {
            self.history.push((self.page, self.page_scroll.offset()));
            if self.history.len() > 50 {
                self.history.remove(0);
            }
            self.show(page, Point::default());
        }
    }

    pub fn back(&mut self) {
        if let Some((page, scroll)) = self.history.pop() {
            self.show(page, scroll);
        } else if matches!(self.page, Page::Repo(_)) {
            self.show(Page::Repos, Point::default());
        }
    }

    fn show(&mut self, page: Page, scroll: Point<Pixels>) {
        self.page = page;
        self.page_scroll.set_offset(scroll);
        if let Page::Repo(id) = page {
            self.ensure_history(id);
        }
    }

    /// The repository list, filtered.
    pub fn show_filter(&mut self, filter: Filter) {
        self.list.filter = filter;
        self.go(Page::Repos);
        self.select_row(0);
    }

    /// Move the list's selection, kept within the list and in view.
    pub fn select_row(&mut self, i: usize) {
        self.list.selected = i.min(self.visible_repos().len().saturating_sub(1));
        self.list.scroll.scroll_to_item(self.list.selected, if i == 0 { ScrollStrategy::Top } else { ScrollStrategy::Center });
    }

    pub fn focus_search(&mut self, window: &mut Window) {
        self.go(Page::Repos);
        self.search.select_all();
        window.focus(&self.search.focus);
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
        let minute = Utc::now().timestamp() / 60;
        if before != self.toasts.len() || minute != self.minute {
            self.minute = minute;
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
                self.token.clear();
                let name = user.name.clone().unwrap_or_else(|| user.login.clone());
                self.enter_session(token, user, true);
                self.toast(ToastKind::Success, format!("Welcome, {name}"), "Fetching your repositories…");
            }
            Event::SignInFailed(e) => {
                let refused = is_unauthorized(&e);
                let root = self.root.clone();
                let Some(l) = self.login_mut() else { return };
                l.busy = false;
                l.device = None;
                l.error = Some(redact(&e));
                // The saved token itself was refused: it won't work next time either.
                if refused && l.stored.take().is_some() {
                    auth::store::clear(&root);
                }
                if l.gh_token.is_none() {
                    self.probe_gh_cli();
                }
            }
            Event::Repos { session, repos } if Some(session) == current => {
                let ids: std::collections::HashSet<u64> = repos.iter().map(|r| r.id).collect();
                self.details.retain(|id, _| ids.contains(id));
                self.repos = repos;
                self.touch();
            }
            Event::Details { session, id, details } if Some(session) == current => {
                // A repository whose checks just turned red: say so (once per change).
                let was = self.details.get(&id).and_then(|d| d.ci.as_ref()).map(|c| c.state);
                let now = details.ci.as_ref().map(|c| c.state);
                if self.settings.ci_alerts && now == Some(CiState::Failing) && was.is_some_and(|w| w != CiState::Failing) {
                    if let Some(name) = self.repo(id).filter(|r| !r.archived).map(|r| r.full_name.clone()) {
                        let body = format!("{name}: the newest commit's checks failed. Click to open it.");
                        self.push_toast(ToastKind::Error, "CI is failing".into(), body, Some(id));
                    }
                }
                self.details.insert(id, details);
                self.touch();
            }
            Event::SyncProgress { session, done, total } if Some(session) == current => {
                self.sync.done = done;
                self.sync.total = total;
            }
            Event::SyncDone { session, errors } if Some(session) == current => {
                self.sync.running = false;
                self.synced_at = Some(Utc::now());
                if !errors.is_empty() {
                    self.toast(ToastKind::Warning, format!("{} could not be read", super::charts::plural_of(errors.len() as u64, "repository", "repositories")), errors[0].clone());
                }
                self.sync.errors = errors.iter().map(|e| redact(e)).collect();
                self.save_cache();
                // A push that came with this sync: its commits belong on the open page.
                if let Page::Repo(id) = self.page {
                    self.ensure_history(id);
                }
            }
            Event::SyncFailed { session, error } if Some(session) == current => {
                self.sync.running = false;
                if is_unauthorized(&error) {
                    self.sign_out();
                    if let Some(l) = self.login_mut() {
                        l.error = Some("Your GitHub sign-in expired or was revoked. Sign in again.".into());
                    }
                } else {
                    // Keep what was read before the failure (the sync time stays as it was).
                    self.save_cache();
                    self.toast(ToastKind::Error, "Sync failed", error.clone());
                    self.sync.error = Some(redact(&error));
                }
            }
            Event::History { session, id, result } if Some(session) == current => {
                match result {
                    Ok(h) => {
                        self.commit_history.insert(id, Loadable::Ready(h));
                    }
                    // (an older history that is still shown beats an error)
                    Err(_) if matches!(self.commit_history.get(&id), Some(Loadable::Ready(_))) => {}
                    Err(e) => {
                        self.commit_history.insert(id, Loadable::Failed(redact(&e)));
                    }
                }
            }
            Event::Avatar { url, bytes } => {
                let slot = bytes
                    .map(|b| {
                        let fmt = match b.as_slice() {
                            [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
                            [b'G', b'I', b'F', ..] => ImageFormat::Gif,
                            [b'R', b'I', b'F', b'F', ..] => ImageFormat::Webp,
                            _ => ImageFormat::Jpeg,
                        };
                        AvatarSlot::Ready(Arc::new(Image::from_bytes(fmt, b)))
                    })
                    .unwrap_or(AvatarSlot::Failed);
                self.avatars.insert(url, slot);
            }
            // (a check that ends after its update was started has nothing to add)
            Event::UpdateChecked { .. } if matches!(self.update, UpdateState::Downloading { .. } | UpdateState::Ready { .. }) => return,
            Event::UpdateChecked { manual, result } => match result {
                Ok(Some(info)) => {
                    if !matches!(&self.update, UpdateState::Available(i) if i.version == info.version) {
                        self.toast(ToastKind::Info, format!("Version {} is available", info.version), "Update in one click from the status bar.");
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
                        self.update = UpdateState::Failed { info: None, error: redact(&e) };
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
                self.update = UpdateState::Failed { info, error: redact(&error) };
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
        } else if self.palette_field.focus.is_focused(window) {
            Some(FieldId::Palette)
        } else {
            None
        }
    }

    /// Whether the focused field is one that's on screen (a page change leaves the focus behind).
    fn field_on_screen(&self, f: FieldId) -> bool {
        match f {
            FieldId::Search => self.session().is_some() && self.page == Page::Repos,
            FieldId::Token => self.session().is_none(),
            FieldId::InstallDir => self.install_offer != Offer::None,
            FieldId::Palette => self.palette.is_some(),
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let cmd = k.modifiers.control || k.modifiers.platform;
        // A dialog comes first: nothing behind it gets the key.
        if self.confirm.is_some() || self.update_dialog_open() {
            if k.key == "escape" {
                self.confirm = None;
                self.show_update_dialog = false;
                cx.notify();
            }
            return;
        }
        if self.palette.is_some() {
            return self.palette_key(k, window, cx);
        }
        let field = self.focused_field(window).filter(|f| self.field_on_screen(*f));
        if let Some(f) = field {
            let target = match f {
                FieldId::Search => &mut self.search,
                FieldId::Token => &mut self.token,
                FieldId::InstallDir => &mut self.install_dir,
                FieldId::Palette => return,
            };
            match target.key(k, cx) {
                Edit::Ignored => {}
                edit => {
                    if f == FieldId::Search && edit == Edit::Changed {
                        self.select_row(0);
                    }
                    return cx.notify();
                }
            }
            match k.key.as_str() {
                "enter" if f == FieldId::Token => return self.sign_in_with_pasted(cx),
                // Esc clears a search first, then leaves it.
                "escape" if f == FieldId::Search && !self.search.text().is_empty() => {
                    self.search.clear();
                    self.select_row(0);
                    return cx.notify();
                }
                "escape" => {
                    window.focus(&self.root_focus);
                    return cx.notify();
                }
                _ => {}
            }
        }
        if self.session().is_none() {
            return;
        }
        let typing = field.is_some();
        let (alt, list) = (k.modifiers.alt, self.page == Page::Repos);
        let row = self.list.selected;
        match (cmd, alt, k.key.as_str()) {
            (true, _, "1") => self.go(Page::Overview),
            (true, _, "2") => self.go(Page::Repos),
            (true, _, "3") => self.go(Page::Maintenance),
            (true, _, "4" | ",") => self.go(Page::Settings),
            (true, _, "k" | "p") => self.open_palette(window),
            (true, _, "f") => self.focus_search(window),
            (false, false, "/") if !typing => self.focus_search(window),
            (true, _, "r") => self.start_sync(k.modifiers.shift),
            (false, _, "f5") => self.start_sync(k.modifiers.shift),
            (_, true, "left") => self.back(),
            (false, false, "backspace" | "escape") if !typing => self.back(),
            (false, false, "down") if list => self.select_row(row + 1),
            (false, false, "up") if list => self.select_row(row.saturating_sub(1)),
            (false, false, "j") if list && !typing => self.select_row(row + 1),
            (false, false, "k") if list && !typing => self.select_row(row.saturating_sub(1)),
            (false, false, "pagedown") if list => self.select_row(row + 10),
            (false, false, "pageup") if list => self.select_row(row.saturating_sub(10)),
            (false, false, "home") if list && !typing => self.select_row(0),
            (false, false, "end") if list && !typing => self.select_row(usize::MAX),
            (false, false, "enter") if list => {
                if let Some(id) = self.visible_repos().get(row).map(|r| r.id) {
                    self.open_repo(id);
                }
            }
            (false, false, "o") if !typing => {
                let url = match self.page {
                    Page::Repo(id) => self.repo(id).map(|r| r.html_url.clone()),
                    Page::Repos => self.visible_repos().get(row).map(|r| r.html_url.clone()),
                    _ => None,
                };
                if let Some(url) = url {
                    super::widgets::open_url(&url);
                }
            }
            (false, false, "c") if !typing => {
                if let Page::Repo(id) = self.page {
                    self.copy_clone_url(id, cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    pub fn copy_clone_url(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(url) = self.repo(id).map(|r| r.clone_url.clone()).filter(|u| !u.is_empty()) else { return };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
        self.toast(ToastKind::Success, "Clone URL copied", url);
    }

    pub fn sign_in_with_pasted(&mut self, cx: &mut Context<Self>) {
        if self.login_state().is_some_and(|l| l.busy) {
            return;
        }
        let t = self.token.text().trim().to_string();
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
        // A field that left the screen must not go on taking the keys.
        if self.focused_field(window).is_some_and(|f| !self.field_on_screen(f)) {
            window.focus(&self.root_focus);
        }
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
            let content = div().relative().flex_1().h_full().min_w(px(0.)).child(page).children(self.sync_progress(t));
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(div().flex_1().min_h(px(0.)).flex().child(self.sidebar(t, window, cx)).child(content))
                .child(self.status_bar(t, cx))
                .into_any_element()
        };
        div()
            .id("root")
            .track_focus(&self.root_focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|app, _, _, cx| {
                    app.back();
                    cx.notify();
                }),
            )
            .size_full()
            .relative()
            .bg(t.bg)
            .font_family(super::theme::FONT)
            .text_color(t.text)
            .text_size(px(13.))
            .child(body)
            .children(self.overlays(t, window, cx))
    }
}
