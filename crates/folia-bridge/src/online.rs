// Online music on a tokio runtime. Callers start a job and poll; nothing here blocks them.
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use folia_core::{AudioInput, AudioQuality, Lyrics, OnlineId, Track};
use folia_omni::{
    Account, Collection, CollectionKind, ExploreEntry, ExploreSection, LoginQr, LoginState, Omni, OmniError, Page,
    Platform, PrefetchPlan, RadioFeed,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::BridgeError;

pub(crate) type CoverFn = dyn Fn(&str, u32) -> Result<Vec<u8>, String> + Send + Sync;
pub(crate) type LocalCoverFn = dyn Fn(&Path, u32) -> Option<Vec<u8>> + Send + Sync;
pub(crate) type AudioFn =
    dyn Fn(Track, AudioQuality, Vec<PathBuf>, Arc<AtomicBool>) -> Result<AudioInput, AudioFailure> + Send + Sync;
pub(crate) type LyricsFn = dyn Fn(&str, &str) -> Result<Option<Lyrics>, String> + Send + Sync;
pub(crate) type PrefetchFn = dyn Fn(PrefetchPlan) + Send + Sync;

#[derive(Clone, Debug)]
pub(crate) enum AudioFailure {
    SubscriptionRequired,
    CustomSourceUnavailable,
    Cancelled,
    Other(String),
}

type SourceReadiness = tokio::sync::watch::Receiver<Option<Result<(), String>>>;

#[derive(Default)]
struct PrefetchState {
    plan: Option<PrefetchPlan>,
    revision: u64,
    generation: u64,
    task: Option<tokio::task::AbortHandle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoginPhase {
    Idle,
    Loading,
    Waiting,
    Scanned,
    Confirmed,
    Expired,
    Failed,
}

#[derive(Clone, Debug)]
pub(crate) struct LoginView {
    pub phase: LoginPhase,
    pub width: usize,
    pub modules: Vec<bool>,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionPhase {
    Resolving,
    SignedOut,
    SignedIn,
}

#[derive(Clone, Debug)]
pub(crate) struct SessionView {
    pub phase: SessionPhase,
    pub provider: String,
    pub user_id: String,
    pub nickname: String,
    pub avatar_url: String,
}

#[derive(Clone, Debug)]
pub(crate) struct SearchView {
    pub loading: bool,
    pub error: String,
    pub query: String,
    pub tracks: Vec<Track>,
    pub has_more: bool,
    pub next_offset: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct Slot<T> {
    pub(crate) loading: bool,
    pub(crate) error: String,
    pub(crate) value: Option<T>,
    /// The value has not been refreshed in this run: it came from disk, or a refresh failed.
    pub(crate) stale: bool,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self { loading: false, error: String::new(), value: None, stale: false }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct CachedFeeds {
    #[serde(default)]
    playlists: Option<Vec<Collection>>,
    #[serde(default)]
    albums: Option<Vec<Collection>>,
    #[serde(default)]
    radio: Option<RadioFeed>,
    #[serde(default)]
    explore: Option<Vec<ExploreSection>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct OnlineCache {
    #[serde(default)]
    profiles: HashMap<String, Account>,
    #[serde(default)]
    feeds: HashMap<String, CachedFeeds>,
}

struct State {
    login_generation: u64,
    login_task: Option<tokio::task::AbortHandle>,
    login: LoginView,
    session: SessionView,
    accounts: HashMap<String, Account>,
    /// Bumped by every `restore` so a slow disk read cannot publish over a newer result.
    cache_generation: u64,
    /// Bumped by every cache mutation; the writer task persists the newest revision only.
    cache_revision: u64,
    cache_saved: u64,
    cache_signal: Arc<tokio::sync::Notify>,
    /// Consecutive failures and the earliest next attempt per feed kind.
    feed_retry: HashMap<String, (u32, std::time::Instant)>,
    search_generation: u64,
    search: SearchView,
    playlists: Slot<Vec<Collection>>,
    albums: Slot<Vec<Collection>>,
    radio: Slot<RadioFeed>,
    explore: Slot<Vec<ExploreSection>>,
    collections: HashMap<String, Collection>,
    open: HashMap<String, Slot<Vec<Track>>>,
    local_matches: HashMap<String, Option<Track>>,
    cache: OnlineCache,
}

impl State {
    fn new() -> Self {
        Self {
            login_generation: 0,
            login_task: None,
            login: LoginView { phase: LoginPhase::Idle, width: 0, modules: Vec::new(), message: String::new() },
            session: SessionView {
                phase: SessionPhase::Resolving,
                provider: String::new(),
                user_id: String::new(),
                nickname: String::new(),
                avatar_url: String::new(),
            },
            accounts: HashMap::new(),
            cache_generation: 0,
            cache_revision: 0,
            cache_saved: 0,
            cache_signal: Arc::new(tokio::sync::Notify::new()),
            feed_retry: HashMap::new(),
            search_generation: 0,
            search: SearchView {
                loading: false,
                error: String::new(),
                query: String::new(),
                tracks: Vec::new(),
                has_more: false,
                next_offset: 0,
            },
            playlists: Slot::default(),
            albums: Slot::default(),
            radio: Slot::default(),
            explore: Slot::default(),
            collections: HashMap::new(),
            open: HashMap::new(),
            local_matches: HashMap::new(),
            cache: OnlineCache::default(),
        }
    }
}

pub(crate) struct OnlineHost {
    omni: Omni,
    runtime: tokio::runtime::Runtime,
    state: Arc<Mutex<State>>,
    login_gate: Arc<tokio::sync::Mutex<()>>,
    sources_ready: SourceReadiness,
    prefetch: Arc<Mutex<PrefetchState>>,
    cache_path: PathBuf,
}

impl OnlineHost {
    pub(crate) fn start(cache: &Path, config: &Path, data: &Path) -> Result<Self, BridgeError> {
        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|error| {
                tracing::error!(error = &error as &dyn std::error::Error, "cannot start the online runtime");
                BridgeError::Online { reason: error.to_string() }
            })?;
        let omni = Omni::new(cache.to_owned(), "Folia".to_owned()).map_err(online_err)?;
        let (initialized, sources_ready) = tokio::sync::watch::channel(None);
        let source_omni = omni.clone();
        let source_config = config.to_owned();
        let source_data = data.to_owned();
        let cache_path = data.join("online-cache.json");
        runtime.spawn(async move {
            // Loading source settings can compile scripts, so never do this on the UI or async worker threads.
            let result = match blocking(source_omni, move |omni| {
                omni.restore_sources(folia_store::Store::at(source_config), source_data)
                    .map(|_| ())
                    .map_err(|error| folia_store::error_chain(&error))
            })
            .await
            {
                Ok(result) => result,
                Err(()) => Err("custom source initialization worker stopped".to_owned()),
            };
            if let Err(error) = &result {
                tracing::warn!(error, "audio source settings could not be restored");
            }
            let _ = initialized.send(Some(result));
        });
        tracing::info!(providers = omni.providers().len(), "online runtime ready");
        let state = Arc::new(Mutex::new(State::new()));
        spawn_cache_writer(&runtime, Arc::clone(&state), cache_path.clone());
        Ok(Self {
            omni,
            runtime,
            state,
            login_gate: Arc::new(tokio::sync::Mutex::new(())),
            sources_ready,
            prefetch: Arc::new(Mutex::new(PrefetchState::default())),
            cache_path,
        })
    }

    pub(crate) fn cover_fetcher(&self) -> Arc<CoverFn> {
        let omni = self.omni.clone();
        let handle = self.runtime.handle().clone();
        Arc::new(move |url: &str, px: u32| {
            let omni = omni.clone();
            let url = url.to_owned();
            handle.block_on(async move {
                let path = omni.fetch_cover(&url, px.max(1)).await.map_err(|error| error.to_string())?;
                std::fs::read(&path).map_err(|error| error.to_string())
            })
        })
    }

    pub(crate) fn audio_fetcher(&self) -> Arc<AudioFn> {
        let omni = self.omni.clone();
        let handle = self.runtime.handle().clone();
        let sources_ready = self.sources_ready.clone();
        Arc::new(move |track: Track, quality: AudioQuality, failed: Vec<PathBuf>, cancelled: Arc<AtomicBool>| {
            let omni = omni.clone();
            let sources_ready = sources_ready.clone();
            handle.block_on(async move {
                tracing::info!(
                    track_id = track.id,
                    title = %track.title,
                    ?quality,
                    provider = track.online.as_ref().map(|o| o.provider.as_str()).unwrap_or("local"),
                    "online audio fetch started"
                );
                let result = tokio::select! {
                    biased;
                    () = audio_cancelled(&cancelled) => Err(AudioFailure::Cancelled),
                    result = async {
                        await_sources(sources_ready).await.map_err(AudioFailure::Other)?;
                        omni.prepare_track_audio_after(&track, quality, &failed).await.map_err(audio_failure)
                    } => result,
                };
                match &result {
                    Ok(_) => tracing::info!(track_id = track.id, "online audio ready"),
                    Err(AudioFailure::Cancelled) => tracing::debug!(track_id = track.id, "online audio cancelled"),
                    Err(AudioFailure::SubscriptionRequired) => {
                        tracing::warn!(track_id = track.id, "online audio subscription required");
                    }
                    Err(AudioFailure::CustomSourceUnavailable) => {
                        tracing::warn!(track_id = track.id, "online audio custom source unavailable");
                    }
                    Err(AudioFailure::Other(msg)) => {
                        tracing::warn!(track_id = track.id, %msg, "online audio fetch failed");
                    }
                }
                if cancelled.load(Ordering::Acquire) { Err(AudioFailure::Cancelled) } else { result }
            })
        })
    }

    pub(crate) fn prefetcher(&self) -> Arc<PrefetchFn> {
        let omni = self.omni.clone();
        let handle = self.runtime.handle().clone();
        let sources_ready = self.sources_ready.clone();
        let state = Arc::clone(&self.prefetch);
        Arc::new(move |plan: PrefetchPlan| {
            let revision = omni.audio_cache_revision();
            let mut guard = state.lock();
            if guard.plan.as_ref() == Some(&plan) && guard.revision == revision {
                return;
            }
            guard.generation = guard.generation.wrapping_add(1);
            let generation = guard.generation;
            if let Some(previous) = guard.task.take() {
                previous.abort();
            }
            guard.plan = Some(plan.clone());
            guard.revision = revision;
            if plan.tracks.is_empty() {
                return;
            }
            let omni = omni.clone();
            let sources_ready = sources_ready.clone();
            let task_state = Arc::clone(&state);
            let task = handle.spawn(async move {
                if let Err(error) = await_sources(sources_ready).await {
                    tracing::debug!(error, "audio prefetch skipped because source initialization failed");
                    return;
                }
                {
                    let mut guard = task_state.lock();
                    if guard.generation != generation {
                        return;
                    }
                    guard.revision = omni.audio_cache_revision();
                }
                omni.prefetch(plan).await;
            });
            guard.task = Some(task.abort_handle());
        })
    }

    pub(crate) fn clear_local_match_cache(&self) {
        self.state.lock().local_matches.clear();
    }

    pub(crate) fn local_cover_matcher(&self) -> Arc<LocalCoverFn> {
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        let handle = self.runtime.handle().clone();
        Arc::new(move |path: &Path, px: u32| {
            let omni = omni.clone();
            let state = Arc::clone(&state);
            let path = path.to_owned();
            handle.block_on(async move {
                let matched = match_local_track(&omni, &state, &path).await?;
                let url = matched.cover_url?;
                if url.is_empty() {
                    return None;
                }
                let cached = omni.fetch_cover(&url, px.max(1)).await.ok()?;
                std::fs::read(&cached).ok().filter(|b| !b.is_empty())
            })
        })
    }

    pub(crate) fn lyrics_fetcher(&self) -> Arc<LyricsFn> {
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        let handle = self.runtime.handle().clone();
        Arc::new(move |provider: &str, song: &str| {
            let omni = omni.clone();
            let state = Arc::clone(&state);
            if provider.is_empty() {
                let path = PathBuf::from(song);
                return handle.block_on(async move {
                    let Some(matched) = match_local_track(&omni, &state, &path).await else {
                        return Ok(None);
                    };
                    let Some(online_id) = matched.online else {
                        return Ok(None);
                    };
                    tracing::info!(
                        path = %path.display(),
                        provider = %online_id.provider,
                        song_id = %online_id.id,
                        "local lyrics matched online"
                    );
                    tokio::time::timeout(std::time::Duration::from_secs(20), omni.lyrics(&online_id))
                        .await
                        .map_err(|_| "lyrics request timed out".to_owned())
                        .and_then(|inner| inner.map_err(|error| error.to_string()))
                });
            }
            let song = OnlineId { provider: provider.to_owned(), id: song.to_owned() };
            tracing::info!(provider = %song.provider, song_id = %song.id, "online lyrics fetch started");
            handle.block_on(async move {
                let res = tokio::time::timeout(std::time::Duration::from_secs(30), omni.lyrics(&song))
                    .await
                    .map_err(|_| "lyrics request timed out".to_owned())
                    .and_then(|inner| inner.map_err(|error| error.to_string()));
                match &res {
                    Ok(Some(lyrics)) => tracing::info!(
                        provider = %song.provider,
                        song_id = %song.id,
                        lines = lyrics.lines.len(),
                        word_timed = lyrics.word_timed,
                        "online lyrics fetched"
                    ),
                    Ok(None) => tracing::info!(
                        provider = %song.provider,
                        song_id = %song.id,
                        "online lyrics empty"
                    ),
                    Err(error) => tracing::warn!(
                        provider = %song.provider,
                        song_id = %song.id,
                        %error,
                        "online lyrics fetch failed"
                    ),
                }
                res
            })
        })
    }

    pub(crate) fn platforms(&self) -> Vec<Platform> {
        self.omni.platforms()
    }

    pub(crate) fn restore(&self, preferred: String) {
        // `restore` is reached from `FoliaBridge.initialize` inside `Application.onCreate`, so
        // nothing here may touch the disk on the calling thread. The cached profile is read and
        // applied on the runtime instead; a cold start still paints the cached wall as soon as
        // the read lands, and the keyring check below still owns the truth.
        let generation = {
            let mut guard = self.state.lock();
            guard.cache_generation = guard.cache_generation.wrapping_add(1);
            guard.cache_generation
        };
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        let cache_path = self.cache_path.clone();
        self.runtime.spawn(async move {
            let read_path = cache_path.clone();
            let cache = match tokio::task::spawn_blocking(move || read_cache(&read_path)).await {
                Ok(cache) => cache,
                Err(error) => {
                    tracing::warn!(error = &error as &dyn std::error::Error, "online cache reader stopped");
                    OnlineCache::default()
                }
            };
            {
                // Block-scoped so the guard is provably dropped before the first await below;
                // a `!Send` parking_lot guard must not live across a suspension point.
                let mut guard = state.lock();
                // A newer restore already published its snapshot; this read is older than it.
                if guard.cache_generation != generation {
                    return;
                }
                guard.cache = cache;
                let provider = if guard.cache.profiles.contains_key(&preferred) {
                    Some(preferred.clone())
                } else {
                    omni.platforms()
                        .into_iter()
                        .find(|platform| guard.cache.profiles.contains_key(platform.id))
                        .map(|platform| platform.id.to_owned())
                };
                if let Some(provider) = provider
                    && let Some(account) = guard.cache.profiles.get(&provider).cloned()
                {
                    guard.accounts.insert(provider.clone(), account.clone());
                    clear_feeds(&mut guard);
                    apply_cached_feeds(&mut guard, &provider, &account.id);
                    guard.session = session_in(&provider, &account);
                    tracing::info!(provider = %provider, user = %account.id, "session restored from cache");
                }
            }
            let preferred_id = preferred.clone();
            let keyring = blocking(omni.clone(), move |omni| {
                let mut ids: Vec<String> = Vec::new();
                // Providers whose keyring read failed are neither signed in nor signed out; their
                // cached profile must survive this prune so a transient keystore error cannot
                // erase a valid session from disk.
                let mut unreadable: Vec<String> = Vec::new();
                for (id, _) in omni.providers() {
                    match omni.restore_session(id) {
                        Ok(true) => ids.push(id.to_owned()),
                        Ok(false) => {}
                        Err(error) => {
                            tracing::warn!(
                                provider = id,
                                error = &error as &dyn std::error::Error,
                                "session restore failed"
                            );
                            unreadable.push(id.to_owned());
                        }
                    }
                }
                ids.sort_by_key(|id| if *id == preferred_id { 0 } else { 1 });
                (ids, unreadable)
            })
            .await;
            let Ok((ids, unreadable)) = keyring else {
                // A keyring that could not be read says nothing about the stored sessions, so it
                // must never prune (and persist) the cache. Only leave the resolving state so the
                // home page does not spin forever.
                tracing::warn!("session keyring could not be read; cached profiles are kept");
                sign_out_if_resolving(&state);
                return;
            };
            let mut keep = ids.clone();
            keep.extend(unreadable);
            let (cached_profiles, mut activated) = {
                let mut guard = state.lock();
                if guard.cache_generation != generation {
                    return;
                }
                let profiles = guard.cache.profiles.len();
                let feeds = guard.cache.feeds.len();
                guard.cache.profiles.retain(|provider, _| keep.iter().any(|id| id == provider));
                let prefixes: Vec<String> = keep.iter().map(|id| format!("{id}\u{1f}")).collect();
                guard.cache.feeds.retain(|key, _| prefixes.iter().any(|prefix| key.starts_with(prefix)));
                // Sessions the keyring no longer holds must leave the disk cache too, or the
                // next cold start resurrects them as a ghost sign-in.
                if guard.cache.profiles.len() != profiles || guard.cache.feeds.len() != feeds {
                    touch_cache(&mut guard);
                }
                guard.accounts.retain(|provider, _| keep.iter().any(|id| id == provider));
                if guard.session.phase == SessionPhase::SignedIn && !keep.iter().any(|id| id == &guard.session.provider)
                {
                    clear_feeds(&mut guard);
                    guard.session = SessionView {
                        phase: SessionPhase::Resolving,
                        provider: String::new(),
                        user_id: String::new(),
                        nickname: String::new(),
                        avatar_url: String::new(),
                    };
                }
                let activated = guard.session.phase == SessionPhase::SignedIn;
                (guard.cache.profiles.clone(), activated)
            };
            for id in &ids {
                if let Some(account) = cached_profiles.get(id).cloned() {
                    let activate = {
                        let mut guard = state.lock();
                        if guard.accounts.contains_key(id) {
                            false
                        } else {
                            guard.accounts.insert(id.clone(), account.clone());
                            let should = !activated && guard.session.phase != SessionPhase::SignedIn;
                            if should {
                                clear_feeds(&mut guard);
                                apply_cached_feeds(&mut guard, id, &account.id);
                                guard.session = session_in(id, &account);
                            }
                            should
                        }
                    };
                    if activate {
                        activated = true;
                        tracing::info!(provider = %id, user = %account.id, "session restored from cache");
                    }
                    let omni = omni.clone();
                    let state = Arc::clone(&state);
                    let provider = id.clone();
                    tokio::spawn(async move {
                        validate_restored_account(omni, state, provider, account).await;
                    });
                    continue;
                }
                match omni.account(id).await {
                    Ok(Some(account)) => {
                        let activate = {
                            let mut guard = state.lock();
                            if guard.cache_generation != generation {
                                return;
                            }
                            let inserted = !guard.accounts.contains_key(id);
                            if inserted {
                                guard.cache.profiles.insert(id.clone(), account.clone());
                                guard.accounts.insert(id.clone(), account.clone());
                            }
                            let should = inserted && !activated && guard.session.phase != SessionPhase::SignedIn;
                            if should {
                                clear_feeds(&mut guard);
                                guard.session = session_in(id, &account);
                            }
                            if inserted {
                                touch_cache(&mut guard);
                            }
                            should
                        };
                        if activate {
                            activated = true;
                            tracing::info!(provider = %id, user = %account.id, "session restored");
                        } else {
                            tracing::info!(provider = %id, user = %account.id, "secondary session restored");
                        }
                    }
                    Ok(None) => {
                        let omni = omni.clone();
                        let id_for_forget = id.clone();
                        let _ = blocking(omni, move |omni| omni.forget_session(&id_for_forget).ok()).await;
                        let mut guard = state.lock();
                        guard.accounts.remove(id);
                        remove_provider_cache(&mut guard.cache, id);
                        touch_cache(&mut guard);
                    }
                    Err(error) => {
                        tracing::warn!(provider = %id, error = &error as &dyn std::error::Error, "account read failed");
                    }
                }
            }
            if !activated {
                let mut guard = state.lock();
                if guard.session.phase == SessionPhase::Resolving {
                    guard.session.phase = SessionPhase::SignedOut;
                }
                tracing::info!("no online session");
            }
        });
    }

    pub(crate) fn begin_login(&self, provider: &str) {
        let mut guard = self.state.lock();
        guard.login_generation = guard.login_generation.wrapping_add(1);
        if let Some(previous) = guard.login_task.take() {
            previous.abort();
        }
        guard.login = LoginView { phase: LoginPhase::Loading, width: 0, modules: Vec::new(), message: String::new() };
        let generation = guard.login_generation;
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        let gate = Arc::clone(&self.login_gate);
        let provider = provider.to_owned();
        let task = self.runtime.spawn(async move {
            // Hold the gate until the old future and its subscription have both been dropped.
            // An old round's cleanup must never cancel a newer QQ subscription.
            let exclusive = match tokio::time::timeout(Duration::from_secs(30), gate.lock_owned()).await {
                Ok(guard) => Arc::new(guard),
                Err(_) => {
                    fail_login_message(&state, generation, "previous sign-in request is still finishing".to_owned());
                    return;
                }
            };
            if !current(&state, generation) {
                return;
            }
            let round = LoginRound { omni: omni.clone(), provider: provider.clone(), exclusive };
            tracing::info!(provider = %provider, "qr login started");
            let Some(qr) = login_request(&state, generation, 30, omni.login_qr(&provider)).await else { return };
            tracing::info!(provider = %provider, "qr code ready");
            if !store_qr(&state, generation, &qr) {
                return;
            }
            let mut transient_errors = 0u32;
            loop {
                if !current(&state, generation) {
                    return;
                }
                let state_now =
                    match tokio::time::timeout(Duration::from_secs(15), omni.check_login(&provider, &qr.key)).await {
                        Ok(Ok(state_now)) => {
                            transient_errors = 0;
                            state_now
                        }
                        Ok(Err(error @ (OmniError::Http(_) | OmniError::QqSocket(_)))) if transient_errors < 20 => {
                            transient_errors += 1;
                            tracing::debug!(provider, transient_errors, %error, "transient login poll error, retrying");
                            tokio::time::sleep(Duration::from_millis(1200)).await;
                            continue;
                        }
                        Err(_) if transient_errors < 20 => {
                            transient_errors += 1;
                            tokio::time::sleep(Duration::from_millis(1200)).await;
                            continue;
                        }
                        Ok(Err(error)) => {
                            fail_login_message(&state, generation, error.to_string());
                            return;
                        }
                        Err(_) => {
                            fail_login_message(&state, generation, "sign-in request timed out".to_owned());
                            return;
                        }
                    };
                if !current(&state, generation) {
                    return;
                }
                match state_now {
                    LoginState::Waiting => {
                        if !update_login(&state, generation, |guard| guard.login.phase = LoginPhase::Waiting) {
                            return;
                        }
                    }
                    LoginState::Scanned => {
                        if !update_login(&state, generation, |guard| guard.login.phase = LoginPhase::Scanned) {
                            return;
                        }
                    }
                    LoginState::Confirmed => {
                        let saving = blocking(omni.clone(), {
                            let provider = provider.clone();
                            let state = Arc::clone(&state);
                            let exclusive = Arc::clone(&round.exclusive);
                            move |omni| {
                                // Blocking keyring calls cannot be aborted. Keep later login rounds
                                // behind this save even if the awaiting UI request is cancelled.
                                let _exclusive = exclusive;
                                if !current(&state, generation) {
                                    return Ok(false);
                                }
                                omni.save_session(&provider).map(|()| true)
                            }
                        });
                        match tokio::time::timeout(Duration::from_secs(30), saving).await {
                            Ok(Ok(Ok(true))) => {}
                            Ok(Ok(Ok(false))) => return,
                            Ok(Ok(Err(error))) => {
                                fail_login(&state, generation, &error);
                                return;
                            }
                            Ok(Err(())) => {
                                fail_login_message(&state, generation, "keyring".to_owned());
                                return;
                            }
                            Err(_) => {
                                fail_login_message(&state, generation, "saving sign-in session timed out".to_owned());
                                return;
                            }
                        }
                        if !current(&state, generation) {
                            return;
                        }
                        match login_request(&state, generation, 30, omni.account(&provider)).await {
                            Some(Some(account)) => {
                                if update_login(&state, generation, |guard| {
                                    let same_account =
                                        guard.cache.profiles.get(&provider).is_some_and(|old| old.id == account.id);
                                    let feeds_match = guard.session.phase == SessionPhase::SignedIn
                                        && guard.session.provider == provider
                                        && guard.session.user_id == account.id;
                                    if !feeds_match {
                                        clear_feeds(guard);
                                        if same_account {
                                            apply_cached_feeds(guard, &provider, &account.id);
                                        }
                                    }
                                    if !same_account {
                                        remove_provider_feeds(&mut guard.cache, &provider);
                                    }
                                    guard.cache.profiles.insert(provider.clone(), account.clone());
                                    guard.accounts.insert(provider.clone(), account.clone());
                                    guard.session = session_in(&provider, &account);
                                    guard.login.phase = LoginPhase::Confirmed;
                                    guard.login.message = account.nickname.clone();
                                    touch_cache(guard);
                                }) {
                                    tracing::info!(provider = %provider, user = %account.id, "signed in");
                                }
                            }
                            Some(None) => {
                                fail_login_message(&state, generation, "account".to_owned());
                            }
                            None => {}
                        }
                        return;
                    }
                    LoginState::Expired => {
                        update_login(&state, generation, |guard| guard.login.phase = LoginPhase::Expired);
                        return;
                    }
                    LoginState::Failed { message, .. } => {
                        fail_login_message(&state, generation, message.unwrap_or_default());
                        return;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        });
        guard.login_task = Some(task.abort_handle());
    }

    pub(crate) fn cancel_login(&self) {
        let mut guard = self.state.lock();
        guard.login_generation = guard.login_generation.wrapping_add(1);
        if let Some(task) = guard.login_task.take() {
            task.abort();
        }
        guard.login = LoginView { phase: LoginPhase::Idle, width: 0, modules: Vec::new(), message: String::new() };
    }

    pub(crate) fn login(&self) -> LoginView {
        self.state.lock().login.clone()
    }

    pub(crate) fn session(&self) -> SessionView {
        self.state.lock().session.clone()
    }

    pub(crate) fn signed_in_accounts(&self) -> Vec<(String, Account)> {
        let guard = self.state.lock();
        self.omni
            .platforms()
            .into_iter()
            .filter_map(|p| guard.accounts.get(p.id).cloned().map(|account| (p.id.to_owned(), account)))
            .collect()
    }

    pub(crate) fn switch_provider(&self, provider: &str) -> bool {
        self.cancel_login();
        let account = {
            let mut guard = self.state.lock();
            let Some(account) = guard.accounts.get(provider).cloned() else {
                return false;
            };
            if guard.session.phase == SessionPhase::SignedIn && guard.session.provider == provider {
                return true;
            }
            clear_feeds(&mut guard);
            apply_cached_feeds(&mut guard, provider, &account.id);
            guard.session = session_in(provider, &account);
            guard.playlists.loading = true;
            guard.playlists.error.clear();
            guard.playlists.stale = false;
            account
        };
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        let provider_id = provider.to_owned();
        let user_id = account.id;
        self.runtime.spawn(refresh_playlists(omni, state, provider_id, user_id));
        tracing::info!(provider, "switched active provider");
        true
    }

    pub(crate) fn begin_logout(&self) {
        let provider = self.state.lock().session.provider.clone();
        self.begin_logout_provider(&provider);
    }

    pub(crate) fn begin_logout_provider(&self, provider: &str) {
        self.cancel_login();
        let provider = provider.to_owned();
        if provider.is_empty() {
            self.state.lock().session = signed_out();
            return;
        }
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        self.runtime.spawn(async move {
            if let Err(error) = omni.logout(&provider).await {
                tracing::warn!(provider = %provider, error = &error as &dyn std::error::Error, "platform logout failed");
            }
            let _ = blocking(omni.clone(), {
                let provider = provider.clone();
                move |omni| omni.forget_session(&provider).ok()
            })
            .await;
            let next_active = {
                let mut guard = state.lock();
                guard.accounts.remove(&provider);
                remove_provider_cache(&mut guard.cache, &provider);
                let next = if guard.session.provider == provider {
                    clear_feeds(&mut guard);
                    let fallback = omni
                        .platforms()
                        .into_iter()
                        .find_map(|p| guard.accounts.get(p.id).cloned().map(|acc| (p.id.to_owned(), acc)));
                    if let Some((next_id, next_acc)) = fallback {
                        apply_cached_feeds(&mut guard, &next_id, &next_acc.id);
                        guard.session = session_in(&next_id, &next_acc);
                        guard.playlists.loading = true;
                        guard.playlists.error.clear();
                        guard.playlists.stale = false;
                        Some((next_id, next_acc.id))
                    } else {
                        guard.session = signed_out();
                        None
                    }
                } else {
                    None
                };
                touch_cache(&mut guard);
                next
            };
            if let Some((next_id, next_user)) = next_active {
                refresh_playlists(omni.clone(), Arc::clone(&state), next_id, next_user).await;
            }
            tracing::info!(provider = %provider, "signed out");
        });
    }

    pub(crate) fn begin_search(&self, provider: &str, query: &str, offset: u32) {
        let query = query.to_owned();
        let provider = provider.to_owned();
        let generation = {
            let mut guard = self.state.lock();
            guard.search_generation = guard.search_generation.wrapping_add(1);
            if offset == 0 {
                guard.search.tracks.clear();
            }
            guard.search.loading = true;
            guard.search.error.clear();
            guard.search.query = query.clone();
            guard.search_generation
        };
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        self.runtime.spawn(async move {
            let page = omni.search(&provider, &query, 20, offset).await;
            let mut guard = state.lock();
            if guard.search_generation != generation {
                return;
            }
            guard.search.loading = false;
            match page {
                Ok(page) => apply_page(&mut guard.search, page, offset),
                Err(error) => {
                    tracing::warn!(error = &error as &dyn std::error::Error, "search failed");
                    guard.search.error = error.to_string();
                }
            }
        });
    }

    pub(crate) fn search(&self) -> SearchView {
        self.state.lock().search.clone()
    }

    pub(crate) fn begin_feed(&self, kind: &str) {
        let (provider, user) = {
            let mut guard = self.state.lock();
            if guard.session.phase != SessionPhase::SignedIn {
                return;
            }
            if feed_ready(&guard, kind) {
                return;
            }
            // A failed feed keeps its cached value, so only the backoff stops the poller from
            // re-requesting on every frame of the home poll.
            if guard.feed_retry.get(kind).is_some_and(|(_, at)| *at > std::time::Instant::now()) {
                return;
            }
            match kind {
                "albums" => {
                    guard.albums.loading = true;
                    guard.albums.error.clear();
                    guard.albums.stale = false;
                }
                "radio" => {
                    guard.radio.loading = true;
                    guard.radio.error.clear();
                    guard.radio.stale = false;
                }
                "explore" => {
                    guard.explore.loading = true;
                    guard.explore.error.clear();
                    guard.explore.stale = false;
                }
                _ => {
                    guard.playlists.loading = true;
                    guard.playlists.error.clear();
                    guard.playlists.stale = false;
                }
            }
            (guard.session.provider.clone(), guard.session.user_id.clone())
        };
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        let kind = kind.to_owned();
        self.runtime.spawn(async move {
            let result = load_feed(&omni, &provider, &user, &kind).await;
            let mut guard = state.lock();
            if guard.session.phase != SessionPhase::SignedIn
                || guard.session.provider != provider
                || guard.session.user_id != user
            {
                return;
            }
            match result {
                Ok(loaded) => {
                    store_feed(&mut guard, &provider, &user, loaded);
                    touch_cache(&mut guard);
                }
                Err(error) => {
                    tracing::warn!(kind = %kind, error = &error as &dyn std::error::Error, "home feed failed");
                    store_feed_error(&mut guard, &kind, error.to_string());
                }
            }
        });
    }

    pub(crate) fn feed_loading(&self, kind: &str) -> bool {
        let guard = self.state.lock();
        match kind {
            "albums" => guard.albums.loading,
            "radio" => guard.radio.loading,
            "explore" => guard.explore.loading,
            _ => guard.playlists.loading,
        }
    }

    pub(crate) fn feed_error(&self, kind: &str) -> String {
        let guard = self.state.lock();
        match kind {
            "albums" => guard.albums.error.clone(),
            "radio" => guard.radio.error.clone(),
            "explore" => guard.explore.error.clone(),
            _ => guard.playlists.error.clone(),
        }
    }

    pub(crate) fn playlists(&self) -> Vec<Collection> {
        self.state.lock().playlists.value.clone().unwrap_or_default()
    }

    pub(crate) fn albums(&self) -> Vec<Collection> {
        self.state.lock().albums.value.clone().unwrap_or_default()
    }

    pub(crate) fn radio(&self) -> Option<RadioFeed> {
        self.state.lock().radio.value.clone()
    }

    pub(crate) fn explore(&self) -> Vec<ExploreSection> {
        self.state.lock().explore.value.clone().unwrap_or_default()
    }

    pub(crate) fn begin_collection(&self, key: &str) {
        let Some(collection) = self.state.lock().collections.get(key).cloned() else {
            self.state.lock().open.insert(
                key.to_owned(),
                Slot { loading: false, error: "unknown collection".to_owned(), value: None, stale: false },
            );
            return;
        };
        {
            let mut guard = self.state.lock();
            if guard.open.get(key).is_some_and(|slot| slot.loading || slot.value.is_some()) {
                return;
            }
            guard.open.insert(key.to_owned(), Slot { loading: true, error: String::new(), value: None, stale: false });
        }
        let omni = self.omni.clone();
        let state = Arc::clone(&self.state);
        let key = key.to_owned();
        self.runtime.spawn(async move {
            tracing::info!(
                provider = %collection.provider,
                collection_id = %collection.id,
                name = %collection.name,
                "collection detail fetch started"
            );
            let result = omni.collection_detail(&collection).await;
            let mut guard = state.lock();
            let slot = guard.open.entry(key).or_default();
            slot.loading = false;
            match result {
                Ok(detail) => {
                    tracing::info!(
                        provider = %collection.provider,
                        collection_id = %collection.id,
                        tracks = detail.tracks.len(),
                        "collection detail loaded"
                    );
                    slot.value = Some(detail.tracks);
                }
                Err(error) => {
                    tracing::warn!(
                        provider = %collection.provider,
                        collection_id = %collection.id,
                        error = &error as &dyn std::error::Error,
                        "collection read failed"
                    );
                    slot.error = error.to_string();
                }
            }
        });
    }

    pub(crate) fn collection_tracks(&self, key: &str) -> Slot<Vec<Track>> {
        self.state.lock().open.get(key).cloned().unwrap_or_default()
    }

    pub(crate) fn collection(&self, key: &str) -> Option<Collection> {
        self.state.lock().collections.get(key).cloned()
    }

    pub(crate) fn remember(&self, collection: Collection) {
        let key = collection_key(&collection);
        self.state.lock().collections.insert(key, collection);
    }

    pub(crate) fn has_daily(&self, provider: &str) -> bool {
        self.omni.has_daily_songs(provider)
    }
}

enum Loaded {
    Playlists(Vec<Collection>),
    Albums(Vec<Collection>),
    Radio(RadioFeed),
    Explore(Vec<ExploreSection>),
}

async fn load_feed(omni: &Omni, provider: &str, user: &str, kind: &str) -> Result<Loaded, OmniError> {
    match kind {
        "albums" => Ok(Loaded::Albums(omni.favorite_albums(provider).await?)),
        "radio" => Ok(Loaded::Radio(omni.radio_feed(provider, 35).await?)),
        "explore" => Ok(Loaded::Explore(omni.explore(provider).await?)),
        _ => Ok(Loaded::Playlists(omni.user_playlists(provider, user).await?)),
    }
}

fn store_feed(state: &mut State, provider: &str, user: &str, loaded: Loaded) {
    let key = feed_cache_key(provider, user);
    let kind = match &loaded {
        Loaded::Playlists(_) => "playlists",
        Loaded::Albums(_) => "albums",
        Loaded::Radio(_) => "radio",
        Loaded::Explore(_) => "explore",
    };
    state.feed_retry.remove(kind);
    match loaded {
        Loaded::Playlists(items) => {
            remember_all(state, &items);
            state.cache.feeds.entry(key).or_default().playlists = Some(items.clone());
            state.playlists = Slot { loading: false, error: String::new(), value: Some(items), stale: false };
        }
        Loaded::Albums(items) => {
            remember_all(state, &items);
            state.cache.feeds.entry(key).or_default().albums = Some(items.clone());
            state.albums = Slot { loading: false, error: String::new(), value: Some(items), stale: false };
        }
        Loaded::Radio(feed) => {
            remember_all(state, &feed.recommended);
            state.cache.feeds.entry(key).or_default().radio = Some(feed.clone());
            state.radio = Slot { loading: false, error: String::new(), value: Some(feed), stale: false };
        }
        Loaded::Explore(sections) => {
            for section in &sections {
                for entry in &section.entries {
                    if let ExploreEntry::Collection(collection) = entry {
                        state.collections.insert(collection_key(collection), collection.clone());
                    }
                }
            }
            state.cache.feeds.entry(key).or_default().explore = Some(sections.clone());
            state.explore = Slot { loading: false, error: String::new(), value: Some(sections), stale: false };
        }
    }
}

fn store_feed_error(state: &mut State, kind: &str, error: String) {
    // Keep the cached value marked stale: `feed_ready` must stay false so the next home poll
    // retries instead of treating a failed refresh as a finished one.
    let failures = state.feed_retry.get(kind).map_or(1, |(count, _)| count.saturating_add(1));
    let retry_at = std::time::Instant::now() + feed_retry_delay(failures);
    state.feed_retry.insert(kind.to_owned(), (failures, retry_at));
    match kind {
        "albums" => {
            state.albums.loading = false;
            state.albums.stale = true;
            state.albums.error = error;
        }
        "radio" => {
            state.radio.loading = false;
            state.radio.stale = true;
            state.radio.error = error;
        }
        "explore" => {
            state.explore.loading = false;
            state.explore.stale = true;
            state.explore.error = error;
        }
        _ => {
            state.playlists.loading = false;
            state.playlists.stale = true;
            state.playlists.error = error;
        }
    }
}

/// Exponential backoff so a failing feed is retried, but not on every 700 ms home poll:
/// 2 s, 4 s, 8 s, 16 s, then a 30 s ceiling.
fn feed_retry_delay(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(5);
    Duration::from_secs(2u64.saturating_pow(doublings).min(30))
}

fn online_err(error: OmniError) -> crate::BridgeError {
    tracing::error!(error = &error as &dyn std::error::Error, "online setup failed");
    crate::BridgeError::Online { reason: error.to_string() }
}

fn feed_cache_key(provider: &str, user: &str) -> String {
    format!("{provider}\u{1f}{user}")
}

fn remove_provider_feeds(cache: &mut OnlineCache, provider: &str) {
    let prefix = format!("{provider}\u{1f}");
    cache.feeds.retain(|key, _| !key.starts_with(&prefix));
}

fn remove_provider_cache(cache: &mut OnlineCache, provider: &str) {
    cache.profiles.remove(provider);
    remove_provider_feeds(cache, provider);
}

fn read_cache(path: &Path) -> OnlineCache {
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<OnlineCache>(&bytes) {
            Ok(cache) => cache,
            Err(error) => {
                tracing::warn!(path = %path.display(), error = &error as &dyn std::error::Error, "online cache is unreadable");
                OnlineCache::default()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => OnlineCache::default(),
        Err(error) => {
            tracing::warn!(path = %path.display(), error = &error as &dyn std::error::Error, "online cache cannot be read");
            OnlineCache::default()
        }
    }
}

fn write_cache(path: &Path, cache: &OnlineCache) -> std::io::Result<()> {
    let bytes =
        serde_json::to_vec(cache).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, path)
}

/// Records a cache mutation. Only the revision is touched here, so the state lock never waits
/// on `serde_json` or the filesystem; the writer task below persists the newest snapshot.
fn touch_cache(state: &mut State) {
    state.cache_revision = state.cache_revision.wrapping_add(1);
    state.cache_signal.notify_one();
}

const CACHE_WRITE_COALESCE: Duration = Duration::from_millis(120);
const CACHE_WRITE_RETRY: Duration = Duration::from_secs(2);

/// Single writer for `online-cache.json`: bursts of mutations collapse into one snapshot, the
/// encoding plus the atomic rename happen off the state lock and off the async worker, and a
/// failed write leaves the revision unsaved so the snapshot is retried instead of dropped.
fn spawn_cache_writer(runtime: &tokio::runtime::Runtime, state: Arc<Mutex<State>>, path: PathBuf) {
    let signal = state.lock().cache_signal.clone();
    runtime.spawn(async move {
        loop {
            signal.notified().await;
            loop {
                tokio::time::sleep(CACHE_WRITE_COALESCE).await;
                let pending = {
                    let guard = state.lock();
                    if guard.cache_saved == guard.cache_revision {
                        None
                    } else {
                        Some((guard.cache_revision, guard.cache.clone()))
                    }
                };
                let Some((revision, snapshot)) = pending else { break };
                let write_path = path.clone();
                match tokio::task::spawn_blocking(move || write_cache(&write_path, &snapshot)).await {
                    Ok(Ok(())) => {
                        let mut guard = state.lock();
                        guard.cache_saved = revision;
                    }
                    Ok(Err(error)) => {
                        tracing::warn!(
                            path = %path.display(),
                            error = &error as &dyn std::error::Error,
                            "online cache cannot be saved; retrying"
                        );
                        tokio::time::sleep(CACHE_WRITE_RETRY).await;
                    }
                    Err(error) => {
                        tracing::warn!(error = &error as &dyn std::error::Error, "online cache writer stopped");
                        break;
                    }
                }
            }
        }
    });
}

fn cached_slot<T>(value: T) -> Slot<T> {
    Slot { loading: false, error: String::new(), value: Some(value), stale: true }
}

fn apply_cached_feeds(state: &mut State, provider: &str, user: &str) {
    let Some(feeds) = state.cache.feeds.get(&feed_cache_key(provider, user)).cloned() else {
        return;
    };
    if let Some(items) = feeds.playlists {
        remember_all(state, &items);
        state.playlists = cached_slot(items);
    }
    if let Some(items) = feeds.albums {
        remember_all(state, &items);
        state.albums = cached_slot(items);
    }
    if let Some(feed) = feeds.radio {
        remember_all(state, &feed.recommended);
        state.radio = cached_slot(feed);
    }
    if let Some(sections) = feeds.explore {
        for section in &sections {
            for entry in &section.entries {
                if let ExploreEntry::Collection(collection) = entry {
                    state.collections.insert(collection_key(collection), collection.clone());
                }
            }
        }
        state.explore = cached_slot(sections);
    }
}

async fn refresh_playlists(omni: Omni, state: Arc<Mutex<State>>, provider: String, user: String) {
    let result = omni.user_playlists(&provider, &user).await;
    let mut guard = state.lock();
    if guard.session.phase != SessionPhase::SignedIn
        || guard.session.provider != provider
        || guard.session.user_id != user
    {
        return;
    }
    guard.playlists.loading = false;
    match result {
        Ok(playlists) => {
            remember_all(&mut guard, &playlists);
            guard.cache.feeds.entry(feed_cache_key(&provider, &user)).or_default().playlists = Some(playlists.clone());
            guard.playlists = Slot { loading: false, error: String::new(), value: Some(playlists), stale: false };
            guard.feed_retry.remove("playlists");
            touch_cache(&mut guard);
        }
        Err(error) => {
            tracing::warn!(provider = %provider, error = &error as &dyn std::error::Error, "playlists were not read");
            store_feed_error(&mut guard, "playlists", error.to_string());
        }
    }
}

async fn validate_restored_account(omni: Omni, state: Arc<Mutex<State>>, provider: String, cached: Account) {
    match omni.account(&provider).await {
        Ok(Some(account)) => {
            let mut guard = state.lock();
            if !guard.accounts.get(&provider).is_some_and(|current| current.id == cached.id) {
                return;
            }
            guard.cache.profiles.insert(provider.clone(), account.clone());
            guard.accounts.insert(provider.clone(), account.clone());
            if guard.session.phase == SessionPhase::SignedIn && guard.session.provider == provider {
                if guard.session.user_id != account.id {
                    clear_feeds(&mut guard);
                    apply_cached_feeds(&mut guard, &provider, &account.id);
                }
                guard.session = session_in(&provider, &account);
            }
            touch_cache(&mut guard);
            tracing::debug!(provider = %provider, user = %account.id, "restored account refreshed");
        }
        Ok(None) => {
            let _ = blocking(omni.clone(), {
                let provider = provider.clone();
                move |omni| omni.forget_session(&provider).ok()
            })
            .await;
            let next_active = {
                let mut guard = state.lock();
                if !guard.accounts.get(&provider).is_some_and(|current| current.id == cached.id) {
                    return;
                }
                guard.accounts.remove(&provider);
                remove_provider_cache(&mut guard.cache, &provider);
                let next = if guard.session.phase == SessionPhase::SignedIn && guard.session.provider == provider {
                    clear_feeds(&mut guard);
                    let fallback = omni.platforms().into_iter().find_map(|platform| {
                        guard.accounts.get(platform.id).cloned().map(|account| (platform.id.to_owned(), account))
                    });
                    if let Some((next_id, next_account)) = fallback {
                        apply_cached_feeds(&mut guard, &next_id, &next_account.id);
                        guard.session = session_in(&next_id, &next_account);
                        Some((next_id, next_account.id))
                    } else {
                        guard.session = signed_out();
                        None
                    }
                } else {
                    None
                };
                touch_cache(&mut guard);
                next
            };
            if let Some((next_id, next_user)) = next_active {
                refresh_playlists(omni, state, next_id, next_user).await;
            }
            tracing::info!(provider = %provider, "restored session expired");
        }
        Err(error) => {
            tracing::warn!(provider = %provider, error = &error as &dyn std::error::Error, "account refresh failed");
        }
    }
}

fn feed_ready(state: &State, kind: &str) -> bool {
    let (loading, has_value, stale) = match kind {
        "albums" => (state.albums.loading, state.albums.value.is_some(), state.albums.stale),
        "radio" => (state.radio.loading, state.radio.value.is_some(), state.radio.stale),
        "explore" => (state.explore.loading, state.explore.value.is_some(), state.explore.stale),
        _ => (state.playlists.loading, state.playlists.value.is_some(), state.playlists.stale),
    };
    loading || (has_value && !stale)
}

pub(crate) fn collection_key(collection: &Collection) -> String {
    format!("{}\u{1f}{}\u{1f}{}", collection.provider, kind_name(collection.kind), collection.id)
}

fn kind_name(kind: CollectionKind) -> &'static str {
    match kind {
        CollectionKind::Playlist => "playlist",
        CollectionKind::Album => "album",
        CollectionKind::DailySongs => "daily",
        CollectionKind::PersonalFm => "fm",
    }
}

fn remember_all(state: &mut State, collections: &[Collection]) {
    for collection in collections {
        state.collections.insert(collection_key(collection), collection.clone());
    }
}

fn session_in(provider: &str, account: &Account) -> SessionView {
    SessionView {
        phase: SessionPhase::SignedIn,
        provider: provider.to_owned(),
        user_id: account.id.clone(),
        nickname: account.nickname.clone(),
        avatar_url: account.avatar_url.clone().unwrap_or_default(),
    }
}

fn signed_out() -> SessionView {
    SessionView {
        phase: SessionPhase::SignedOut,
        provider: String::new(),
        user_id: String::new(),
        nickname: String::new(),
        avatar_url: String::new(),
    }
}

/// Leaves the resolving phase when the keyring could not answer at all, without touching any
/// cached profile. Kept outside the async block so no `!Send` guard enters the generator.
fn sign_out_if_resolving(state: &Mutex<State>) {
    let mut guard = state.lock();
    if guard.session.phase == SessionPhase::Resolving {
        guard.session.phase = SessionPhase::SignedOut;
    }
}

fn current(state: &Mutex<State>, generation: u64) -> bool {
    state.lock().login_generation == generation
}

async fn await_sources(mut readiness: SourceReadiness) -> Result<(), String> {
    loop {
        let state = readiness.borrow().clone();
        if let Some(result) = state {
            return result;
        }
        readiness.changed().await.map_err(|_| "audio source initialization did not complete".to_owned())?;
    }
}

async fn audio_cancelled(cancelled: &AtomicBool) {
    while !cancelled.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn audio_failure(error: OmniError) -> AudioFailure {
    match error {
        OmniError::SubscriptionRequired => AudioFailure::SubscriptionRequired,
        OmniError::CustomSourceUnavailable => AudioFailure::CustomSourceUnavailable,
        error => AudioFailure::Other(error_text(&error)),
    }
}

struct LoginRound {
    omni: Omni,
    provider: String,
    exclusive: Arc<tokio::sync::OwnedMutexGuard<()>>,
}

impl Drop for LoginRound {
    fn drop(&mut self) {
        if let Err(error) = self.omni.cancel_login(&self.provider) {
            tracing::warn!(provider = %self.provider, error = &error as &dyn std::error::Error, "sign-in cleanup failed");
        }
    }
}

async fn login_request<T>(
    state: &Mutex<State>,
    generation: u64,
    seconds: u64,
    request: impl Future<Output = Result<T, OmniError>>,
) -> Option<T> {
    match tokio::time::timeout(Duration::from_secs(seconds), request).await {
        Ok(Ok(value)) => Some(value),
        Ok(Err(error)) => {
            fail_login(state, generation, &error);
            None
        }
        Err(_) => {
            fail_login_message(state, generation, "sign-in request timed out; retry to get a new code".to_owned());
            None
        }
    }
}

fn update_login(state: &Mutex<State>, generation: u64, update: impl FnOnce(&mut State)) -> bool {
    let mut guard = state.lock();
    if guard.login_generation != generation {
        return false;
    }
    update(&mut guard);
    true
}

fn store_qr(state: &Mutex<State>, generation: u64, qr: &LoginQr) -> bool {
    update_login(state, generation, |guard| {
        guard.login.phase = LoginPhase::Waiting;
        guard.login.width = qr.width;
        guard.login.modules = qr.modules.clone();
        guard.login.message.clear();
    })
}

fn fail_login(state: &Mutex<State>, generation: u64, error: &OmniError) {
    tracing::warn!(error = error as &dyn std::error::Error, "sign-in failed");
    fail_login_message(state, generation, error_text(error));
}

fn fail_login_message(state: &Mutex<State>, generation: u64, message: String) {
    update_login(state, generation, |guard| {
        guard.login.phase = LoginPhase::Failed;
        guard.login.width = 0;
        guard.login.modules.clear();
        guard.login.message = message;
    });
}

fn error_text(error: &OmniError) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(next) = source {
        text.push_str(": ");
        text.push_str(&next.to_string());
        source = std::error::Error::source(next);
    }
    text
}

fn apply_page(search: &mut SearchView, page: Page<Track>, offset: u32) {
    if offset == 0 {
        search.tracks = page.items;
    } else {
        search.tracks.extend(page.items);
    }
    search.has_more = page.has_more;
    search.next_offset = page.next_offset;
}

fn clear_feeds(guard: &mut State) {
    guard.playlists = Slot::default();
    guard.albums = Slot::default();
    guard.radio = Slot::default();
    guard.explore = Slot::default();
    guard.collections.clear();
    guard.open.clear();
    // A new session must not inherit the previous one's backoff window.
    guard.feed_retry.clear();
}

async fn match_local_track(omni: &Omni, state: &Mutex<State>, path: &Path) -> Option<Track> {
    let key = path.to_string_lossy().into_owned();
    if let Some(cached) = state.lock().local_matches.get(&key).cloned() {
        return cached;
    }
    let query = clean_local_query(path);
    let Some(query) = query else {
        state.lock().local_matches.insert(key, None);
        return None;
    };
    let providers = search_providers(omni, state);
    for provider in providers {
        let Ok(Ok(page)) = tokio::time::timeout(Duration::from_secs(10), omni.search(&provider, &query, 5, 0)).await
        else {
            continue;
        };
        let picked = page
            .items
            .iter()
            .find(|t| t.cover_url.as_deref().is_some_and(|u| !u.is_empty()))
            .or_else(|| page.items.first())
            .cloned();
        if let Some(track) = picked {
            tracing::info!(%query, provider = %provider, matched = %track.title, "local track matched online");
            state.lock().local_matches.insert(key, Some(track.clone()));
            return Some(track);
        }
    }
    state.lock().local_matches.insert(key, None);
    None
}

fn search_providers(omni: &Omni, state: &Mutex<State>) -> Vec<String> {
    let active = state.lock().session.provider.clone();
    let mut order = Vec::new();
    if !active.is_empty() {
        order.push(active);
    }
    for (id, _) in omni.providers() {
        if !order.iter().any(|existing| existing == id) {
            order.push(id.to_owned());
        }
    }
    order
}

// Extract a clean song query from a local filename, dropping bracketed tags and opaque CDN hashes.
fn clean_local_query(path: &Path) -> Option<String> {
    let raw = path.file_stem()?.to_string_lossy();
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0u32;
    for ch in raw.chars() {
        match ch {
            '[' | '(' | '【' | '（' => depth = depth.saturating_add(1),
            ']' | ')' | '】' | '）' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = cleaned.trim_matches(|c: char| c == '-' || c == '_' || c == '.').trim();
    if trimmed.len() < 2 {
        return None;
    }
    // Skip opaque hash-like CDN filenames such as "obj_wo3DlMOGwrbDjj7DisKw_57989003288_...".
    let is_ascii_only = trimmed.is_ascii();
    let underscore_count = trimmed.chars().filter(|&c| c == '_').count();
    let has_space = trimmed.contains(' ');
    if is_ascii_only && !has_space && (trimmed.len() >= 28 || underscore_count >= 3) {
        return None;
    }
    Some(trimmed.to_owned())
}

async fn blocking<T: Send + 'static>(omni: Omni, job: impl FnOnce(Omni) -> T + Send + 'static) -> Result<T, ()> {
    match tokio::task::spawn_blocking(move || job(omni)).await {
        Ok(value) => Ok(value),
        Err(_) => {
            tracing::error!("blocking online task stopped");
            Err(())
        }
    }
}
