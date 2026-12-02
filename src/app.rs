//! Neap Application Coordinator (The Elm Architecture MVU).

use iced::futures::SinkExt;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Mutex};

use api::{ApiError, DeviceAuthPollStatus, PlaylistItem, TidalClient, Track};
use audio::{AudioEvent, AudioPlayer, PlaybackStatus};
use iced::widget::{column, container, row, stack, text, text_input};
use iced::{Alignment, Element, Length, Padding, Subscription, Task};

use crate::message::{
    AddToPlaylistOutcome, CoverLoadOutcome, Message, SearchResultsPayload, ShortcutAction,
};
use crate::platform::{self, OsMediaCommand, OsMediaController};
use crate::state::catalog::{ContextMenuTarget, DuplicateTrackPrompt};
use crate::state::{
    AlbumSortColumn, AuthState, CatalogState, CollectionTab, NavTab, PlaybackState, SearchTab,
    SettingsTab, SortDirection, ViewRoute,
};
use crate::theme;
use crate::views;

pub struct Neap {
    pub client: TidalClient,
    pub player: AudioPlayer,
    pub audio_event_rx: Arc<Mutex<mpsc::Receiver<AudioEvent>>>,
    pub os_media: Option<OsMediaController>,
    pub os_media_tx: mpsc::UnboundedSender<OsMediaCommand>,
    pub os_media_rx: Arc<Mutex<mpsc::UnboundedReceiver<OsMediaCommand>>>,

    pub auth: AuthState,
    pub catalog: CatalogState,
    pub playback: PlaybackState,
    pub cover_semaphore: Arc<tokio::sync::Semaphore>,
    pub settings: crate::storage::UserSettings,
    pub last_settings_save: Option<std::time::Instant>,
    pub last_position_save: Option<std::time::Instant>,
}

impl Neap {
    pub fn new() -> (Self, Task<Message>) {
        let client = TidalClient::with_default_config();
        let settings = crate::storage::UserSettings::load_or_default();
        let initial_output =
            audio::OutputDeviceSelection::from_option(settings.audio_output_device.clone());
        let (player, event_rx) = AudioPlayer::spawn_with_output(initial_output)
            .expect("Failed to initialize audio subsystem");
        let (os_media_tx, os_media_rx) = mpsc::unbounded_channel();

        views::smooth_scroll::set_smooth_scrolling_enabled(settings.smooth_scrolling);

        let mut playback = PlaybackState::new();
        playback.set_volume(settings.volume);
        playback.is_muted = settings.is_muted;
        playback.quality_tier = settings.quality_tier;

        if settings.restore_playback_on_launch {
            let restored_queue = crate::storage::queue::load_queue();
            if !restored_queue.is_empty() {
                playback.queue = restored_queue;
            } else if let Some(ref track) = settings.last_track {
                playback.queue.set_repeat_mode(settings.repeat_mode);
                playback.queue.set_shuffled(settings.is_shuffled);
                playback.queue.set_tracks(vec![track.clone()], Some(0));
            } else {
                playback.queue.set_repeat_mode(settings.repeat_mode);
                playback.queue.set_shuffled(settings.is_shuffled);
            }
        } else {
            playback.queue.set_repeat_mode(settings.repeat_mode);
            playback.queue.set_shuffled(settings.is_shuffled);
        }

        let restored_cover_task = if settings.restore_playback_on_launch {
            if let Some(track) = playback.current_track().cloned() {
                let clamped_pos = Duration::from_millis(settings.last_position_ms)
                    .min(Duration::from_secs(track.duration));
                playback.current_position = clamped_pos;
                playback.status = PlaybackStatus::Stopped;
                track
                    .cover_url(160)
                    .map(|url| fetch_playback_cover_task(client.http().clone(), track.id, url))
                    .unwrap_or_else(Task::none)
            } else {
                Task::none()
            }
        } else {
            Task::none()
        };

        let initial_volume = if settings.is_muted {
            0.0
        } else {
            playback.volume
        };
        let player_clone = player.clone();
        tokio::spawn(async move {
            let _ = player_clone.set_volume(initial_volume).await;
        });

        let mut catalog = CatalogState::new();
        catalog.window_width = settings.window_width;
        catalog.tracks_sort = settings.tracks_sort;
        catalog.albums_sort = settings.albums_sort;
        catalog.playlists_sort = settings.playlists_sort;

        let app = Self {
            client,
            player,
            audio_event_rx: Arc::new(Mutex::new(event_rx)),
            os_media: None,
            os_media_tx,
            os_media_rx: Arc::new(Mutex::new(os_media_rx)),
            auth: AuthState::CheckingSavedSession,
            catalog,
            playback,
            cover_semaphore: Arc::new(tokio::sync::Semaphore::new(12)),
            settings,
            last_settings_save: None,
            last_position_save: None,
        };

        let init_task = iced::window::get_latest()
            .and_then(|id| {
                iced::window::run_with_handle(id, |handle| {
                    #[cfg(target_os = "windows")]
                    if let iced::window::raw_window_handle::RawWindowHandle::Win32(h) =
                        handle.as_raw()
                    {
                        let hwnd = h.hwnd.get();
                        platform::install_window_subclass(hwnd);
                        return Some(hwnd);
                    }
                    #[cfg(not(target_os = "windows"))]
                    let _ = handle;
                    None
                })
            })
            .map(Message::WindowHandleReady);

        (
            app,
            Task::batch(vec![
                Task::done(Message::CheckSavedSession),
                init_task,
                restored_cover_task,
            ]),
        )
    }

    fn sync_settings_from_state(&mut self) {
        self.settings.volume = self.playback.volume;
        self.settings.is_muted = self.playback.is_muted;
        self.settings.quality_tier = self.playback.quality_tier;
        self.settings.repeat_mode = self.playback.queue.repeat_mode();
        self.settings.is_shuffled = self.playback.queue.is_shuffled();
        self.settings.tracks_sort = self.catalog.tracks_sort;
        self.settings.albums_sort = self.catalog.albums_sort;
        self.settings.playlists_sort = self.catalog.playlists_sort;
        self.settings.last_track = self.playback.current_track().cloned();
        self.settings.last_position_ms = self.playback.current_position.as_millis() as u64;
    }

    pub fn persist_settings(&mut self, force: bool) {
        let now = std::time::Instant::now();
        if !force {
            if let Some(last) = self.last_settings_save {
                if now.duration_since(last) < std::time::Duration::from_millis(1000) {
                    return;
                }
            }
        }
        self.last_settings_save = Some(now);
        self.sync_settings_from_state();
        self.settings.save_async();
    }

    pub fn persist_settings_sync(&mut self) {
        self.last_settings_save = Some(std::time::Instant::now());
        self.sync_settings_from_state();
        if let Err(err) = self.settings.save() {
            tracing::warn!("Failed to persist settings on exit: {err}");
        }
    }

    pub fn persist_queue_async(&self) {
        crate::storage::queue::save_queue_async(&self.playback.queue);
    }

    pub fn persist_queue_sync(&self) {
        if let Err(err) = crate::storage::queue::save_queue_sync(&self.playback.queue) {
            tracing::warn!("Failed to persist queue on exit: {err}");
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            // --- Authentication & Session ---
            Message::CheckSavedSession => {
                let client = self.client.clone();
                Task::perform(
                    async move {
                        let session_path = crate::storage::StoragePaths::session_file();
                        let loaded = match client.load_session_from_file(&session_path).await {
                            Ok(session) => Ok(session),
                            Err(_) if !crate::storage::StoragePaths::is_portable() => {
                                // Fallback to legacy default path when not running in portable mode
                                if let Ok(legacy_path) =
                                    api::auth::session::AuthSession::default_file_path()
                                {
                                    if legacy_path != session_path && legacy_path.exists() {
                                        client.load_session_from_file(&legacy_path).await
                                    } else {
                                        return Ok(None);
                                    }
                                } else {
                                    return Ok(None);
                                }
                            }
                            Err(_) => return Ok(None),
                        };

                        match loaded {
                            Ok(session) => {
                                if session.is_expired() {
                                    match client.refresh_session().await {
                                        Ok(_) => {
                                            let _ =
                                                client.save_session_to_file(&session_path).await;
                                            Ok(client.session().await)
                                        }
                                        Err(e) => Err(e.to_string()),
                                    }
                                } else {
                                    Ok(Some(session))
                                }
                            }
                            Err(_) => Ok(None),
                        }
                    },
                    Message::SessionLoaded,
                )
            }
            Message::SessionLoaded(result) => {
                match result {
                    Ok(Some(session)) => {
                        let (user_id, email, username, full_name, country_code) =
                            if let Some(u) = session.user {
                                (u.user_id, u.email, u.username, u.full_name, u.country_code)
                            } else {
                                (0, None, None, None, None)
                            };
                        self.auth = AuthState::Authenticated {
                            user_id,
                            email,
                            username,
                            full_name,
                            country_code,
                        };
                        return Task::batch(vec![
                            Task::done(Message::LoadFavorites),
                            Task::done(Message::LoadAlbums),
                            Task::done(Message::LoadArtists),
                            Task::done(Message::LoadPlaylists),
                            Task::done(Message::LoadUserPlaylists),
                            Task::done(Message::BuildSearchIndex),
                        ]);
                    }
                    Ok(None) => {
                        self.auth = AuthState::LoggedOut { error: None };
                    }
                    Err(err) => {
                        self.auth = AuthState::LoggedOut { error: Some(err) };
                    }
                }
                Task::none()
            }
            Message::StartDeviceAuth => {
                let client = self.client.clone();
                Task::perform(
                    async move {
                        client
                            .request_device_code()
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::DeviceAuthReceived,
                )
            }
            Message::DeviceAuthReceived(result) => {
                match result {
                    Ok(auth_data) => {
                        self.auth = AuthState::Authorizing {
                            auth_data,
                            is_polling: true,
                            status_msg: Some("Waiting for authorization...".into()),
                            error: None,
                        };
                    }
                    Err(err) => {
                        self.auth = AuthState::LoggedOut { error: Some(err) };
                    }
                }
                Task::none()
            }
            Message::PollTick => {
                if let AuthState::Authorizing {
                    ref auth_data,
                    is_polling,
                    ..
                } = self.auth
                {
                    if is_polling {
                        let client = self.client.clone();
                        let device_code = auth_data.device_code.clone();
                        return Task::perform(
                            async move {
                                client
                                    .poll_device_token(&device_code)
                                    .await
                                    .map_err(|e| e.to_string())
                            },
                            Message::PollResult,
                        );
                    }
                }
                Task::none()
            }
            Message::PollResult(result) => {
                match result {
                    Ok(DeviceAuthPollStatus::Success(token_response)) => {
                        let (user_id, email, username, full_name, country_code) =
                            if let Some(u) = token_response.user {
                                (u.user_id, u.email, u.username, u.full_name, u.country_code)
                            } else {
                                (0, None, None, None, None)
                            };
                        let client = self.client.clone();
                        self.auth = AuthState::Authenticated {
                            user_id,
                            email,
                            username,
                            full_name,
                            country_code,
                        };

                        return Task::perform(
                            async move {
                                let session_path = crate::storage::StoragePaths::session_file();
                                let _ = client.save_session_to_file(&session_path).await;
                            },
                            |_| Message::CheckSavedSession,
                        );
                    }
                    Ok(DeviceAuthPollStatus::Pending) => {}
                    Ok(DeviceAuthPollStatus::SlowDown) => {}
                    Ok(DeviceAuthPollStatus::Expired) => {
                        if let AuthState::Authorizing {
                            ref mut is_polling,
                            ref mut error,
                            ref mut status_msg,
                            ..
                        } = self.auth
                        {
                            *is_polling = false;
                            *status_msg = None;
                            *error = Some("Device code expired. Please request a new code.".into());
                        }
                    }
                    Ok(DeviceAuthPollStatus::Denied) => {
                        if let AuthState::Authorizing {
                            ref mut is_polling,
                            ref mut error,
                            ref mut status_msg,
                            ..
                        } = self.auth
                        {
                            *is_polling = false;
                            *status_msg = None;
                            *error = Some("Authorization denied by user.".into());
                        }
                    }
                    Err(err) => {
                        if let AuthState::Authorizing { ref mut error, .. } = self.auth {
                            *error = Some(err);
                        }
                    }
                }
                Task::none()
            }
            Message::OpenBrowser(url) => {
                let _ = open::that_detached(url);
                Task::none()
            }
            Message::CopyCode(code) => iced::clipboard::write(code),
            Message::Logout => {
                let client = self.client.clone();
                let player = self.player.clone();
                if let Some(ref mut media) = self.os_media {
                    media.clear_metadata();
                }
                self.auth = AuthState::LoggedOut { error: None };
                self.catalog = CatalogState::new();
                self.playback = PlaybackState::new();
                self.settings.last_track = None;
                self.settings.last_position_ms = 0;
                self.persist_settings_sync();

                Task::perform(
                    async move {
                        let _ = player.stop().await;
                        client.clear_session().await;
                        let session_path = crate::storage::StoragePaths::session_file();
                        let _ = tokio::fs::remove_file(&session_path).await;
                        if !crate::storage::StoragePaths::is_portable() {
                            if let Ok(legacy) = api::auth::session::AuthSession::default_file_path()
                            {
                                if legacy != session_path {
                                    let _ = tokio::fs::remove_file(legacy).await;
                                }
                            }
                        }
                        crate::storage::queue::remove_queue_file_async().await;
                    },
                    |_| Message::CheckSavedSession,
                )
            }

            // --- Navigation ---
            Message::SelectTab(tab) => {
                self.catalog.close_queue();
                self.catalog.close_track_context_menu();
                self.catalog.close_album_sort_menu();
                self.catalog.close_playlist_sort_menu();
                self.catalog.close_new_menu();
                self.catalog.close_create_modal();
                let route = match tab {
                    NavTab::Collection | NavTab::SaveForLater => {
                        ViewRoute::Collection(self.catalog.collection_tab)
                    }
                    NavTab::Search => ViewRoute::Search,
                    NavTab::Settings => ViewRoute::Settings(self.catalog.settings_tab),
                };
                self.catalog.history.navigate_to(route);
                self.catalog.set_tab(tab);
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();

                if tab == NavTab::Collection {
                    if self.catalog.collection_tab == CollectionTab::Albums {
                        if self.catalog.albums_sort
                            != (AlbumSortColumn::DateAdded, SortDirection::Descending)
                        {
                            self.catalog.albums_sort =
                                (AlbumSortColumn::DateAdded, SortDirection::Descending);
                            return Task::done(Message::LoadAlbums);
                        } else if self.catalog.favorite_albums.is_empty()
                            && !self.catalog.is_loading_albums
                        {
                            return Task::done(Message::LoadAlbums);
                        } else {
                            return self.sync_and_fetch_album_covers();
                        }
                    } else if self.catalog.collection_tab == CollectionTab::Artists {
                        if self.catalog.favorite_artists.is_empty()
                            && !self.catalog.is_loading_artists
                        {
                            return Task::done(Message::LoadArtists);
                        } else {
                            return self.sync_and_fetch_artist_covers();
                        }
                    } else if self.catalog.collection_tab == CollectionTab::Playlists {
                        if self.catalog.collection_playlists.is_empty()
                            && !self.catalog.is_loading_playlists
                        {
                            return Task::done(Message::LoadPlaylists);
                        } else {
                            return self.sync_and_fetch_playlist_covers();
                        }
                    }
                }

                if tab == NavTab::Search {
                    return self.sync_and_fetch_search_covers();
                }

                Task::none()
            }
            Message::SelectCollectionTab(tab) => {
                self.catalog.close_queue();
                self.catalog.close_track_context_menu();
                self.catalog.close_album_sort_menu();
                self.catalog.close_playlist_sort_menu();
                self.catalog.close_new_menu();
                self.catalog.close_create_modal();
                if !tab.is_enabled() {
                    return Task::none();
                }
                self.catalog.collection_tab = tab;
                self.catalog.set_tab(NavTab::Collection);
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                if matches!(self.catalog.history.current(), ViewRoute::Collection(_)) {
                    self.catalog
                        .history
                        .replace_current(ViewRoute::Collection(tab));
                } else {
                    self.catalog.history.navigate_to(ViewRoute::Collection(tab));
                }

                if tab == CollectionTab::Albums {
                    if self.catalog.albums_sort
                        != (AlbumSortColumn::DateAdded, SortDirection::Descending)
                    {
                        self.catalog.albums_sort =
                            (AlbumSortColumn::DateAdded, SortDirection::Descending);
                        return Task::done(Message::LoadAlbums);
                    } else if self.catalog.favorite_albums.is_empty()
                        && !self.catalog.is_loading_albums
                    {
                        return Task::done(Message::LoadAlbums);
                    } else {
                        return self.sync_and_fetch_album_covers();
                    }
                } else if tab == CollectionTab::Artists {
                    if self.catalog.favorite_artists.is_empty() && !self.catalog.is_loading_artists
                    {
                        return Task::done(Message::LoadArtists);
                    } else {
                        return self.sync_and_fetch_artist_covers();
                    }
                } else if tab == CollectionTab::Playlists {
                    if self.catalog.collection_playlists.is_empty()
                        && !self.catalog.is_loading_playlists
                    {
                        return Task::done(Message::LoadPlaylists);
                    } else {
                        return self.sync_and_fetch_playlist_covers();
                    }
                }
                Task::none()
            }
            Message::SelectSettingsTab(tab) => {
                self.catalog.close_queue();
                self.catalog.close_track_context_menu();
                self.catalog.close_album_sort_menu();
                self.catalog.close_playlist_sort_menu();
                self.catalog.close_new_menu();
                self.catalog.close_create_modal();
                self.catalog.set_tab(NavTab::Settings);
                self.catalog.settings_tab = tab;
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                if matches!(self.catalog.history.current(), ViewRoute::Settings(_)) {
                    self.catalog
                        .history
                        .replace_current(ViewRoute::Settings(tab));
                } else {
                    self.catalog.history.navigate_to(ViewRoute::Settings(tab));
                }
                Task::none()
            }
            Message::OpenAccountSettings => {
                Task::done(Message::SelectSettingsTab(SettingsTab::Account))
            }
            Message::NavigateBack => {
                if let Some(target) = self.catalog.history.go_back().cloned() {
                    return self.apply_route(target);
                }
                Task::none()
            }
            Message::NavigateForward => {
                if let Some(target) = self.catalog.history.go_forward().cloned() {
                    return self.apply_route(target);
                }
                Task::none()
            }

            // --- Settings ---
            Message::SetQualityTier(tier) => self.apply_quality_tier(tier),
            Message::ToggleGaplessPlayback => {
                self.settings.gapless_playback = !self.settings.gapless_playback;
                self.persist_settings(true);
                self.reconcile_preload()
            }
            Message::ToggleRestorePlaybackOnLaunch => {
                self.settings.restore_playback_on_launch =
                    !self.settings.restore_playback_on_launch;
                self.persist_settings(true);
                Task::none()
            }
            Message::ToggleSmoothScrolling => {
                self.settings.smooth_scrolling = !self.settings.smooth_scrolling;
                views::smooth_scroll::set_smooth_scrolling_enabled(self.settings.smooth_scrolling);
                self.persist_settings(true);
                Task::none()
            }
            Message::SelectAudioOutputDevice(device_id) => {
                self.settings.audio_output_device = device_id.clone();
                self.persist_settings(true);
                let player = self.player.clone();
                let selection = audio::OutputDeviceSelection::from_option(device_id);
                tokio::spawn(async move {
                    let _ = player.set_output_device(selection).await;
                });
                Task::none()
            }
            Message::ClearImageCache => {
                self.catalog.clear_album_cover_cache();
                self.catalog.artist_covers.clear();
                self.catalog.playlist_covers.clear();
                self.catalog.hover_album_covers.clear();
                self.catalog.hover_album_order.clear();
                self.catalog.hover_artist_covers.clear();
                self.catalog.hover_artist_order.clear();
                self.catalog.failed_artist_covers.clear();
                self.catalog.failed_playlist_covers.clear();
                self.catalog.failed_hover_albums.clear();
                self.catalog.failed_hover_artists.clear();
                self.show_playlist_feedback("Cleared cached cover art", false)
            }
            Message::ResetWindowGeometry => {
                let defaults = crate::storage::UserSettings::default();
                self.settings.window_width = defaults.window_width;
                self.settings.window_height = defaults.window_height;
                self.settings.window_x = None;
                self.settings.window_y = None;
                self.persist_settings(true);
                self.show_playlist_feedback(
                    "Window layout reset to 1280x800 centered for next launch",
                    false,
                )
            }

            // --- Search Index ---
            Message::BuildSearchIndex => {
                if self.catalog.is_indexing || self.catalog.is_indexed {
                    return Task::none();
                }
                self.catalog.is_indexing = true;
                let client = self.client.clone();

                Task::perform(
                    async move {
                        let (tracks_res, albums_res, artists_res) = tokio::join!(
                            client.get_all_compact_tracks(),
                            client.get_all_compact_albums(),
                            client.get_all_compact_artists(),
                        );
                        let tracks = tracks_res.map_err(|e| e.to_string())?;
                        let albums = albums_res.map_err(|e| e.to_string())?;
                        let artists = artists_res.map_err(|e| e.to_string())?;
                        Ok((tracks, albums, artists))
                    },
                    Message::SearchIndexBuilt,
                )
            }
            Message::SearchIndexBuilt(result) => {
                match result {
                    Ok((tracks, albums, artists)) => {
                        self.catalog.set_search_index(tracks, albums, artists);
                    }
                    Err(err) => {
                        self.catalog.is_indexing = false;
                        tracing::warn!("Failed to build compact search index: {err}");
                    }
                }
                Task::none()
            }

            // --- Global Catalog Search ---
            Message::SearchInputChanged(query) => {
                self.catalog.set_search_query(&query);
                if query.trim().is_empty() {
                    self.catalog.clear_search();
                    Task::none()
                } else {
                    self.catalog.search_debounce_gen += 1;
                    let gen = self.catalog.search_debounce_gen;
                    Task::perform(
                        async move {
                            tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                            gen
                        },
                        Message::SearchDebounceTick,
                    )
                }
            }
            Message::SearchDebounceTick(gen) => {
                if gen == self.catalog.search_debounce_gen {
                    self.execute_search(false)
                } else {
                    Task::none()
                }
            }
            Message::SearchSubmit => {
                self.catalog.search_debounce_gen += 1;
                self.execute_search(false)
            }
            Message::SearchClear => {
                self.catalog.search_debounce_gen += 1;
                self.catalog.clear_search();
                Task::none()
            }
            Message::SearchSelectTab(tab) => {
                self.catalog.set_search_tab(tab);
                let snap_task = iced::widget::scrollable::snap_to(
                    iced::widget::scrollable::Id::new(views::search::SEARCH_SCROLLABLE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                );
                let query = self.catalog.search.query.trim().to_string();
                if query.is_empty() {
                    snap_task
                } else if query == self.catalog.search.executed_query
                    && self.catalog.is_active_search_tab_loaded()
                {
                    Task::batch(vec![snap_task, self.sync_and_fetch_search_covers()])
                } else {
                    Task::batch(vec![snap_task, self.execute_search(true)])
                }
            }
            Message::SearchScrolled(viewport) => {
                let bounds = viewport.bounds();
                let content_bounds = viewport.content_bounds();
                let offset_y = viewport.absolute_offset().y;

                self.catalog.search.scroll_y = offset_y;
                self.catalog.search.viewport_height = bounds.height;

                self.catalog.search.scroll_generation =
                    self.catalog.search.scroll_generation.wrapping_add(1);
                let current_gen = self.catalog.search.scroll_generation;
                let debounce_task = Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        current_gen
                    },
                    Message::SearchScrollDebounceTick,
                );

                let remaining = content_bounds.height - (offset_y + bounds.height);
                if remaining < 400.0 {
                    if let Some((request_id, next_offset)) =
                        self.catalog.start_loading_more_search()
                    {
                        let query = self.catalog.search.executed_query.clone();
                        let tab = self.catalog.search.active_tab;
                        let load_task =
                            self.dispatch_search_fetch(request_id, tab, query, next_offset, true);
                        return Task::batch(vec![debounce_task, load_task]);
                    }
                }

                debounce_task
            }
            Message::SearchScrollDebounceTick(gen) => {
                if gen == self.catalog.search.scroll_generation {
                    self.sync_and_fetch_search_covers()
                } else {
                    Task::none()
                }
            }
            Message::SearchResultsLoaded {
                request_id,
                append,
                result,
            } => {
                if request_id != self.catalog.search.request_id {
                    return Task::none();
                }

                match result {
                    Ok(payload) => {
                        match payload {
                            SearchResultsPayload::All(global) => {
                                self.catalog.set_search_results_all(global);
                            }
                            SearchResultsPayload::Tracks(res) => {
                                self.catalog.set_search_results_tracks(res, append);
                            }
                            SearchResultsPayload::Albums(res) => {
                                self.catalog.set_search_results_albums(res, append);
                            }
                            SearchResultsPayload::Artists(res) => {
                                self.catalog.set_search_results_artists(res, append);
                            }
                            SearchResultsPayload::Playlists(res) => {
                                self.catalog.set_search_results_playlists(res, append);
                            }
                        }
                        return self.sync_and_fetch_search_covers();
                    }
                    Err(err) => {
                        self.catalog.search.is_loading = false;
                        self.catalog.search.tracks_paging.is_loading_more = false;
                        self.catalog.search.albums_paging.is_loading_more = false;
                        self.catalog.search.artists_paging.is_loading_more = false;
                        self.catalog.search.playlists_paging.is_loading_more = false;
                        if !append {
                            self.catalog.search.error = Some(err);
                        }
                    }
                }
                Task::none()
            }
            Message::HoverAlbumPreview {
                album_id,
                cover_url,
            } => {
                if self.catalog.get_album_preview_cover(album_id).is_some()
                    || self.catalog.in_flight_hover_albums.contains(&album_id)
                    || self.catalog.failed_hover_albums.contains(&album_id)
                {
                    return Task::none();
                }
                self.catalog.in_flight_hover_albums.insert(album_id);
                let http = self.client.http().clone();
                let sem = Arc::clone(&self.cover_semaphore);
                Task::perform(
                    async move { fetch_and_decode_cover(http, sem, cover_url, false).await },
                    move |outcome| Message::HoverAlbumCoverLoaded { album_id, outcome },
                )
            }
            Message::HoverAlbumCoverLoaded { album_id, outcome } => {
                self.catalog.in_flight_hover_albums.remove(&album_id);
                match outcome {
                    CoverLoadOutcome::Loaded(w, h, pixels) => {
                        self.catalog.insert_hover_album_cover(
                            album_id,
                            iced::widget::image::Handle::from_rgba(w, h, pixels),
                        );
                    }
                    CoverLoadOutcome::Failed => {
                        self.catalog.failed_hover_albums.insert(album_id);
                    }
                    CoverLoadOutcome::Cancelled => {}
                }
                Task::none()
            }
            Message::HoverArtistPreview {
                artist_id,
                picture_url,
            } => {
                if self.catalog.get_artist_preview_cover(artist_id).is_some()
                    || self.catalog.in_flight_hover_artists.contains(&artist_id)
                    || self.catalog.failed_hover_artists.contains(&artist_id)
                {
                    return Task::none();
                }
                self.catalog.in_flight_hover_artists.insert(artist_id);
                let client = self.client.clone();
                let http = self.client.http().clone();
                let sem = Arc::clone(&self.cover_semaphore);
                Task::perform(
                    async move {
                        let resolved_url = match picture_url {
                            Some(url) => Some(url),
                            None => client
                                .get_artist(artist_id)
                                .await
                                .ok()
                                .and_then(|a| a.picture_url(320)),
                        };
                        match resolved_url {
                            Some(url) => fetch_and_decode_cover(http, sem, url, true).await,
                            None => CoverLoadOutcome::Failed,
                        }
                    },
                    move |outcome| Message::HoverArtistCoverLoaded { artist_id, outcome },
                )
            }
            Message::HoverArtistCoverLoaded { artist_id, outcome } => {
                self.catalog.in_flight_hover_artists.remove(&artist_id);
                match outcome {
                    CoverLoadOutcome::Loaded(w, h, pixels) => {
                        self.catalog.insert_hover_artist_cover(
                            artist_id,
                            iced::widget::image::Handle::from_rgba(w, h, pixels),
                        );
                    }
                    CoverLoadOutcome::Failed => {
                        self.catalog.failed_hover_artists.insert(artist_id);
                    }
                    CoverLoadOutcome::Cancelled => {}
                }
                Task::none()
            }
            Message::LoadFavorites => {
                self.catalog.is_loading_favorites = true;
                self.catalog.clear_error();
                let client = self.client.clone();
                let (order, dir) = match self.catalog.tracks_sort {
                    Some((col, dir)) => {
                        (Some(col.api_order_param()), Some(dir.api_direction_param()))
                    }
                    None => (Some("DATE"), Some("DESC")),
                };

                Task::perform(
                    async move {
                        client
                            .get_favorite_tracks_page(50, 0, order, dir)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::FavoritesLoaded,
                )
            }
            Message::AllTracksLoaded(_result) => Task::none(),
            Message::FavoritesLoaded(result) => {
                match result {
                    Ok(page) => {
                        self.catalog.set_favorites_page(page);
                        return iced::widget::scrollable::snap_to(
                            iced::widget::scrollable::Id::new(
                                views::favorites::TRACKS_SCROLLABLE_ID,
                            ),
                            iced::widget::scrollable::RelativeOffset::START,
                        );
                    }
                    Err(err) => {
                        self.catalog.is_loading_favorites = false;
                        self.catalog
                            .set_error(format!("Failed to load favorite tracks: {err}"));
                    }
                }
                Task::none()
            }
            Message::LoadMoreFavorites => {
                if self.catalog.is_loading_more_tracks || !self.catalog.has_more_tracks() {
                    return Task::none();
                }
                self.catalog.is_loading_more_tracks = true;
                let client = self.client.clone();
                let offset = self.catalog.tracks_next_offset;
                let (order, dir) = match self.catalog.tracks_sort {
                    Some((col, dir)) => {
                        (Some(col.api_order_param()), Some(dir.api_direction_param()))
                    }
                    None => (Some("DATE"), Some("DESC")),
                };

                Task::perform(
                    async move {
                        client
                            .get_favorite_tracks_page(50, offset, order, dir)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::MoreFavoritesLoaded,
                )
            }
            Message::MoreFavoritesLoaded(result) => {
                self.catalog.is_loading_more_tracks = false;
                match result {
                    Ok(page) => {
                        self.catalog.append_favorites(page);
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to load more tracks: {err}"));
                    }
                }
                Task::none()
            }
            Message::TrackSearchInputChanged(query) => {
                self.catalog.set_track_search_query(query);
                iced::widget::scrollable::snap_to(
                    iced::widget::scrollable::Id::new(views::favorites::TRACKS_SCROLLABLE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                )
            }
            Message::ClearTrackSearch => {
                self.catalog.clear_track_search();
                iced::widget::scrollable::snap_to(
                    iced::widget::scrollable::Id::new(views::favorites::TRACKS_SCROLLABLE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                )
            }
            Message::TracksScrolled(viewport) => {
                let offset_y = viewport.absolute_offset().y;
                let viewport_h = viewport.bounds().height;
                let content_h = viewport.content_bounds().height;

                self.catalog.tracks_scroll_y = offset_y;
                self.catalog.tracks_viewport_height = viewport_h;

                if content_h > viewport_h
                    && offset_y + viewport_h + 300.0 >= content_h
                    && self.catalog.has_more_tracks()
                    && !self.catalog.is_loading_more_tracks
                    && !self.catalog.is_loading_favorites
                {
                    Task::done(Message::LoadMoreFavorites)
                } else {
                    Task::none()
                }
            }
            Message::SortTracks(col) => {
                self.catalog.sort_favorite_tracks(col);
                self.persist_settings(true);
                Task::done(Message::LoadFavorites)
            }
            Message::ToggleFavoriteTrack(track_id) => {
                let is_liked = self.catalog.toggle_track_favorite(track_id);
                let client = self.client.clone();

                Task::perform(
                    async move {
                        let res = if is_liked {
                            client.add_favorite_track(track_id).await
                        } else {
                            client.remove_favorite_track(track_id).await
                        };
                        res.map_err(|e| e.to_string())
                    },
                    move |result| Message::FavoriteTrackToggled {
                        track_id,
                        is_liked,
                        result,
                    },
                )
            }
            Message::FavoriteTrackToggled {
                track_id,
                is_liked,
                result,
            } => {
                if let Err(err) = result {
                    self.catalog.set_track_favorite(track_id, !is_liked);
                    self.catalog
                        .set_error(format!("Failed to update favorite track: {err}"));
                }
                Task::none()
            }

            // --- Favorite IDs Synchronization ---
            Message::SyncFavoriteTrackIds => {
                if self.catalog.is_syncing_favorite_track_ids {
                    return Task::none();
                }
                self.catalog.is_syncing_favorite_track_ids = true;
                let client = self.client.clone();
                Task::perform(
                    async move {
                        client
                            .get_all_favorite_track_ids()
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::FavoriteTrackIdsLoaded,
                )
            }
            Message::FavoriteTrackIdsLoaded(result) => {
                self.catalog.is_syncing_favorite_track_ids = false;
                match result {
                    Ok(ids) => {
                        self.catalog.set_favorite_track_ids(ids);
                    }
                    Err(err) => {
                        tracing::warn!("Failed to sync favorite track IDs: {err}");
                    }
                }
                Task::none()
            }
            Message::SyncFavoriteAlbumIds => {
                if self.catalog.is_syncing_favorite_album_ids {
                    return Task::none();
                }
                self.catalog.is_syncing_favorite_album_ids = true;
                let client = self.client.clone();
                Task::perform(
                    async move {
                        client
                            .get_all_favorite_album_ids()
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::FavoriteAlbumIdsLoaded,
                )
            }
            Message::FavoriteAlbumIdsLoaded(result) => {
                self.catalog.is_syncing_favorite_album_ids = false;
                match result {
                    Ok(ids) => {
                        self.catalog.set_favorite_album_ids(ids);
                    }
                    Err(err) => {
                        tracing::warn!("Failed to sync favorite album IDs: {err}");
                    }
                }
                Task::none()
            }

            // --- Albums ---
            Message::LoadAlbums => {
                self.catalog.is_loading_albums = true;
                self.catalog.clear_error();
                let client = self.client.clone();
                let (col, dir) = self.catalog.albums_sort;
                let order = Some(col.api_order_param());
                let order_direction = Some(dir.api_direction_param());

                Task::perform(
                    async move {
                        client
                            .get_favorite_albums_page(50, 0, order, order_direction)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::AlbumsLoaded,
                )
            }
            Message::AllAlbumsLoaded(_result) => Task::none(),
            Message::AlbumsLoaded(result) => {
                match result {
                    Ok(page) => {
                        self.catalog.set_albums_page(page);
                        if self.catalog.current_tab == NavTab::Collection
                            && self.catalog.collection_tab == CollectionTab::Albums
                            && self.catalog.selected_album.is_none()
                        {
                            return self.sync_and_fetch_album_covers();
                        }
                    }
                    Err(err) => {
                        self.catalog.is_loading_albums = false;
                        self.catalog
                            .set_error(format!("Failed to load favorite albums: {err}"));
                    }
                }
                Task::none()
            }
            Message::LoadMoreAlbums => {
                if self.catalog.is_loading_more_albums || !self.catalog.has_more_albums() {
                    return Task::none();
                }
                self.catalog.is_loading_more_albums = true;
                let client = self.client.clone();
                let offset = self.catalog.albums_next_offset;
                let (col, dir) = self.catalog.albums_sort;
                let order = Some(col.api_order_param());
                let dir = Some(dir.api_direction_param());

                Task::perform(
                    async move {
                        client
                            .get_favorite_albums_page(50, offset, order, dir)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::MoreAlbumsLoaded,
                )
            }
            Message::MoreAlbumsLoaded(result) => {
                self.catalog.is_loading_more_albums = false;
                match result {
                    Ok(page) => {
                        self.catalog.append_albums(page);
                        if self.catalog.current_tab == NavTab::Collection
                            && self.catalog.collection_tab == CollectionTab::Albums
                            && self.catalog.selected_album.is_none()
                        {
                            return self.sync_and_fetch_album_covers();
                        }
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to load more albums: {err}"));
                    }
                }
                Task::none()
            }
            Message::AlbumSearchInputChanged(query) => {
                self.catalog.set_album_search_query(query);
                let snap_task = iced::widget::scrollable::snap_to(
                    iced::widget::scrollable::Id::new(views::albums::ALBUMS_SCROLLABLE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                );
                let cover_task = self.sync_and_fetch_album_covers();
                Task::batch(vec![snap_task, cover_task])
            }
            Message::ClearAlbumSearch => {
                self.catalog.clear_album_search();
                let snap_task = iced::widget::scrollable::snap_to(
                    iced::widget::scrollable::Id::new(views::albums::ALBUMS_SCROLLABLE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                );
                let cover_task = self.sync_and_fetch_album_covers();
                Task::batch(vec![snap_task, cover_task])
            }
            Message::ToggleAlbumSortMenu => {
                self.catalog.toggle_album_sort_menu();
                Task::none()
            }
            Message::CloseAlbumSortMenu => {
                self.catalog.close_album_sort_menu();
                Task::none()
            }
            Message::SelectAlbumSort(col) => {
                self.catalog.select_album_sort(col);
                self.persist_settings(true);
                let snap_task = iced::widget::scrollable::snap_to(
                    iced::widget::scrollable::Id::new(views::albums::ALBUMS_SCROLLABLE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                );
                Task::batch(vec![snap_task, Task::done(Message::LoadAlbums)])
            }
            Message::AlbumsScrolled(viewport) => {
                let offset_y = viewport.absolute_offset().y;
                let viewport_h = viewport.bounds().height;
                let content_h = viewport.content_bounds().height;

                self.catalog.albums_scroll_y = offset_y;
                self.catalog.albums_viewport_height = viewport_h;

                self.catalog.albums_scroll_generation =
                    self.catalog.albums_scroll_generation.wrapping_add(1);
                let current_gen = self.catalog.albums_scroll_generation;

                let mut tasks = Vec::new();
                tasks.push(Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        current_gen
                    },
                    Message::AlbumsScrollDebounceTick,
                ));

                if content_h > viewport_h
                    && offset_y + viewport_h + 400.0 >= content_h
                    && self.catalog.has_more_albums()
                    && !self.catalog.is_loading_more_albums
                    && !self.catalog.is_loading_albums
                {
                    tasks.push(Task::done(Message::LoadMoreAlbums));
                }

                Task::batch(tasks)
            }
            Message::AlbumsScrollDebounceTick(gen) => {
                if gen == self.catalog.albums_scroll_generation {
                    self.sync_and_fetch_album_covers()
                } else {
                    Task::none()
                }
            }
            Message::AlbumCoverLoaded {
                album_id,
                requested_size,
                outcome,
            } => {
                self.catalog
                    .finish_album_cover_in_flight(album_id, requested_size);
                match outcome {
                    CoverLoadOutcome::Loaded(w, h, pixels) => {
                        if self.catalog.is_album_cover_needed(album_id) {
                            self.catalog.store_album_cover(
                                album_id,
                                requested_size,
                                iced::widget::image::Handle::from_rgba(w, h, pixels),
                            );
                        }
                    }
                    CoverLoadOutcome::Cancelled => {
                        if self.catalog.is_album_cover_needed(album_id)
                            && self.catalog.needs_album_cover(
                                album_id,
                                crate::state::catalog::ALBUM_GRID_COVER_SIZE,
                            )
                        {
                            return self.sync_and_fetch_album_covers();
                        }
                    }
                    CoverLoadOutcome::Failed => {
                        self.catalog.failed_album_covers.insert(album_id);
                    }
                }
                Task::none()
            }
            Message::SelectAlbum(album) => {
                self.catalog.close_queue();
                self.catalog.close_album_sort_menu();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                self.catalog.set_tab(NavTab::Collection);
                self.catalog.collection_tab = CollectionTab::Albums;
                self.catalog
                    .history
                    .navigate_to(ViewRoute::AlbumDetail(Box::new(album.clone())));
                let album_id = album.id;
                let cover_url = album.cover_url(crate::state::catalog::ALBUM_GRID_COVER_SIZE);
                self.catalog.select_album(album);

                let client = self.client.clone();
                let client_meta = self.client.clone();
                let mut tasks = vec![
                    Task::perform(
                        async move {
                            client
                                .get_album_tracks(album_id)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        move |result| Message::AlbumTracksLoaded { album_id, result },
                    ),
                    Task::perform(
                        async move {
                            client_meta
                                .get_album(album_id)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        move |result| Message::AlbumLoaded { album_id, result },
                    ),
                ];

                if !self.catalog.favorite_track_ids_loaded
                    && !self.catalog.is_syncing_favorite_track_ids
                {
                    tasks.push(Task::done(Message::SyncFavoriteTrackIds));
                }

                // Ensure album cover is loaded or upgraded to crisp 640x640 resolution
                if self
                    .catalog
                    .needs_album_cover(album_id, crate::state::catalog::ALBUM_GRID_COVER_SIZE)
                {
                    if let Some(url) = cover_url {
                        self.catalog.mark_album_cover_in_flight(
                            album_id,
                            crate::state::catalog::ALBUM_GRID_COVER_SIZE,
                        );
                        tasks.push(self.fetch_single_album_cover(
                            album_id,
                            crate::state::catalog::ALBUM_GRID_COVER_SIZE,
                            url,
                        ));
                    }
                }

                Task::batch(tasks)
            }
            Message::CloseAlbumDetail => {
                if self.catalog.history.can_go_back() {
                    Task::done(Message::NavigateBack)
                } else {
                    self.catalog.close_album_detail();
                    Task::none()
                }
            }
            Message::AlbumLoaded { album_id, result } => {
                if let Some(ref mut selected) = self.catalog.selected_album {
                    if selected.id == album_id {
                        if let Ok(full_album) = result {
                            if selected.cover.is_none() {
                                selected.cover = full_album.cover.clone();
                            }
                            if selected.artist.is_none() {
                                selected.artist = full_album.artist.clone();
                            }
                            if selected.artists.is_empty() {
                                selected.artists = full_album.artists.clone();
                            }
                            if selected.release_date.is_none() {
                                selected.release_date = full_album.release_date.clone();
                            }
                            if selected.album_type.is_none() {
                                selected.album_type = full_album.album_type.clone();
                            }

                            // If cover was missing in initial stub (or cached at lower res), fetch at 640x640
                            if self.catalog.needs_album_cover(
                                album_id,
                                crate::state::catalog::ALBUM_GRID_COVER_SIZE,
                            ) {
                                if let Some(url) = full_album
                                    .cover_url(crate::state::catalog::ALBUM_GRID_COVER_SIZE)
                                {
                                    self.catalog.mark_album_cover_in_flight(
                                        album_id,
                                        crate::state::catalog::ALBUM_GRID_COVER_SIZE,
                                    );
                                    return self.fetch_single_album_cover(
                                        album_id,
                                        crate::state::catalog::ALBUM_GRID_COVER_SIZE,
                                        url,
                                    );
                                }
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::AlbumTracksLoaded { album_id, result } => {
                if let Some(ref selected) = self.catalog.selected_album {
                    if selected.id == album_id {
                        match result {
                            Ok(tracks) => {
                                self.catalog.set_album_tracks(tracks);
                            }
                            Err(err) => {
                                self.catalog
                                    .set_error(format!("Failed to load album tracks: {err}"));
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::PlayAlbum(album) => {
                if !self.catalog.album_tracks.is_empty() {
                    let tracks = self.catalog.album_tracks.clone();
                    self.playback.queue.set_context_label(Some(album.title));
                    if let Some(first) = self.playback.queue.play_sequential(tracks, 0).cloned() {
                        return self.play_resolved_track(first);
                    }
                } else {
                    let album_id = album.id;
                    let client = self.client.clone();
                    return Task::perform(
                        async move {
                            client
                                .get_album_tracks(album_id)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        move |res| Message::AlbumTracksLoadedForPlay {
                            album_id,
                            result: res,
                        },
                    );
                }
                Task::none()
            }
            Message::AlbumTracksLoadedForPlay {
                album_id: _,
                result,
            } => {
                match result {
                    Ok(tracks) => {
                        self.catalog.set_album_tracks(tracks.clone());
                        let label = self
                            .catalog
                            .selected_album
                            .as_ref()
                            .map(|a| a.title.clone());
                        self.playback.queue.set_context_label(label);
                        if let Some(first) = self.playback.queue.play_sequential(tracks, 0).cloned()
                        {
                            return self.play_resolved_track(first);
                        }
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to load album tracks: {err}"));
                    }
                }
                Task::none()
            }
            Message::ShuffleAlbum(album) => {
                if !self.catalog.album_tracks.is_empty() {
                    let tracks = self.catalog.album_tracks.clone();
                    self.playback.queue.set_context_label(Some(album.title));
                    if let Some(first) = self.playback.queue.play_shuffled(tracks).cloned() {
                        return self.play_resolved_track(first);
                    }
                } else {
                    let album_id = album.id;
                    let client = self.client.clone();
                    return Task::perform(
                        async move {
                            client
                                .get_album_tracks(album_id)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        move |res| Message::AlbumTracksLoadedForShuffle {
                            album_id,
                            result: res,
                        },
                    );
                }
                Task::none()
            }
            Message::AlbumTracksLoadedForShuffle {
                album_id: _,
                result,
            } => {
                match result {
                    Ok(tracks) => {
                        self.catalog.set_album_tracks(tracks.clone());
                        let label = self
                            .catalog
                            .selected_album
                            .as_ref()
                            .map(|a| a.title.clone());
                        self.playback.queue.set_context_label(label);
                        if let Some(first) = self.playback.queue.play_shuffled(tracks).cloned() {
                            return self.play_resolved_track(first);
                        }
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to load album tracks for shuffle: {err}"));
                    }
                }
                Task::none()
            }
            Message::SortAlbumTracks(col) => {
                self.catalog.sort_album_tracks(col);
                Task::none()
            }
            Message::ToggleFavoriteAlbum(album_id) => {
                let is_liked = self.catalog.toggle_album_favorite(album_id);
                let client = self.client.clone();

                Task::perform(
                    async move {
                        let res = if is_liked {
                            client.add_favorite_album(album_id).await
                        } else {
                            client.remove_favorite_album(album_id).await
                        };
                        res.map_err(|e| e.to_string())
                    },
                    move |result| Message::FavoriteAlbumToggled {
                        album_id,
                        is_liked,
                        result,
                    },
                )
            }
            Message::FavoriteAlbumToggled {
                album_id,
                is_liked,
                result,
            } => {
                if let Err(err) = result {
                    self.catalog.set_album_favorite(album_id, !is_liked);
                    self.catalog
                        .set_error(format!("Failed to update favorite album: {err}"));
                }
                Task::none()
            }

            // --- Artists ---
            Message::LoadArtists => {
                self.catalog.is_loading_artists = true;
                self.catalog.clear_error();
                let client = self.client.clone();

                Task::perform(
                    async move {
                        client
                            .get_favorite_artists_page(50, 0, None, None)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::ArtistsLoaded,
                )
            }
            Message::AllArtistsLoaded(_result) => Task::none(),
            Message::ArtistsLoaded(result) => {
                match result {
                    Ok(page) => {
                        self.catalog.set_artists_page(page);
                        if self.catalog.current_tab == NavTab::Collection
                            && self.catalog.collection_tab == CollectionTab::Artists
                            && self.catalog.selected_artist.is_none()
                        {
                            return self.sync_and_fetch_artist_covers();
                        }
                    }
                    Err(err) => {
                        self.catalog.is_loading_artists = false;
                        self.catalog
                            .set_error(format!("Failed to load favorite artists: {err}"));
                    }
                }
                Task::none()
            }
            Message::LoadMoreArtists => {
                if self.catalog.is_loading_more_artists || !self.catalog.has_more_artists() {
                    return Task::none();
                }
                self.catalog.is_loading_more_artists = true;
                let client = self.client.clone();
                let offset = self.catalog.artists_next_offset;

                Task::perform(
                    async move {
                        client
                            .get_favorite_artists_page(50, offset, None, None)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::MoreArtistsLoaded,
                )
            }
            Message::MoreArtistsLoaded(result) => {
                self.catalog.is_loading_more_artists = false;
                match result {
                    Ok(page) => {
                        self.catalog.append_artists(page);
                        if self.catalog.current_tab == NavTab::Collection
                            && self.catalog.collection_tab == CollectionTab::Artists
                            && self.catalog.selected_artist.is_none()
                        {
                            return self.sync_and_fetch_artist_covers();
                        }
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to load more artists: {err}"));
                    }
                }
                Task::none()
            }
            Message::ArtistSearchInputChanged(query) => {
                self.catalog.set_artist_search_query(query);
                let snap_task = iced::widget::scrollable::snap_to(
                    iced::widget::scrollable::Id::new(views::artists::ARTISTS_SCROLLABLE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                );
                let cover_task = self.sync_and_fetch_artist_covers();
                Task::batch(vec![snap_task, cover_task])
            }
            Message::ClearArtistSearch => {
                self.catalog.clear_artist_search();
                let snap_task = iced::widget::scrollable::snap_to(
                    iced::widget::scrollable::Id::new(views::artists::ARTISTS_SCROLLABLE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                );
                let cover_task = self.sync_and_fetch_artist_covers();
                Task::batch(vec![snap_task, cover_task])
            }
            Message::ArtistsScrolled(viewport) => {
                let offset_y = viewport.absolute_offset().y;
                let viewport_h = viewport.bounds().height;
                let content_h = viewport.content_bounds().height;

                self.catalog.artists_scroll_y = offset_y;
                self.catalog.artists_viewport_height = viewport_h;

                self.catalog.artists_scroll_generation =
                    self.catalog.artists_scroll_generation.wrapping_add(1);
                let current_gen = self.catalog.artists_scroll_generation;

                let mut tasks = Vec::new();
                tasks.push(Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        current_gen
                    },
                    Message::ArtistsScrollDebounceTick,
                ));

                if content_h > viewport_h
                    && offset_y + viewport_h + 400.0 >= content_h
                    && self.catalog.has_more_artists()
                    && !self.catalog.is_loading_more_artists
                    && !self.catalog.is_loading_artists
                {
                    tasks.push(Task::done(Message::LoadMoreArtists));
                }

                Task::batch(tasks)
            }
            Message::ArtistsScrollDebounceTick(gen) => {
                if gen == self.catalog.artists_scroll_generation {
                    self.sync_and_fetch_artist_covers()
                } else {
                    Task::none()
                }
            }
            Message::ArtistCoverLoaded { artist_id, outcome } => {
                self.catalog.in_flight_artist_covers.remove(&artist_id);
                match outcome {
                    CoverLoadOutcome::Loaded(w, h, pixels) => {
                        if self.catalog.is_artist_cover_needed(artist_id) {
                            self.catalog.artist_covers.insert(
                                artist_id,
                                iced::widget::image::Handle::from_rgba(w, h, pixels),
                            );
                        }
                    }
                    CoverLoadOutcome::Cancelled => {
                        if self.catalog.is_artist_cover_needed(artist_id)
                            && !self.catalog.artist_covers.contains_key(&artist_id)
                        {
                            return self.sync_and_fetch_artist_covers();
                        }
                    }
                    CoverLoadOutcome::Failed => {
                        self.catalog.failed_artist_covers.insert(artist_id);
                    }
                }
                Task::none()
            }
            Message::SelectArtist(artist) => {
                self.catalog.close_queue();
                self.catalog.close_album_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                self.catalog.set_tab(NavTab::Collection);
                self.catalog.collection_tab = CollectionTab::Artists;
                self.catalog
                    .history
                    .navigate_to(ViewRoute::ArtistDetail(Box::new(artist.clone())));
                let artist_id = artist.id;
                self.catalog.select_artist(artist.clone());
                let client = self.client.clone();

                let mut tasks = Vec::new();
                if !self.catalog.artist_covers.contains_key(&artist_id)
                    && !self.catalog.in_flight_artist_covers.contains(&artist_id)
                    && !self.catalog.failed_artist_covers.contains(&artist_id)
                {
                    if let Some(pic_url) = artist.picture_url(320) {
                        self.catalog.in_flight_artist_covers.insert(artist_id);
                        tasks.push(self.fetch_single_artist_cover(artist_id, pic_url));
                    }
                }

                tasks.push(Task::perform(
                    async move {
                        let bio_fut = client.get_artist_bio(artist_id);
                        let tracks_fut = client.get_artist_top_tracks(artist_id, 20);
                        let albums_fut = client.get_artist_albums(artist_id, 100);
                        let (bio_res, tracks_res, albums_res) =
                            tokio::join!(bio_fut, tracks_fut, albums_fut);
                        (
                            bio_res.map_err(|e| e.to_string()),
                            tracks_res.map_err(|e| e.to_string()),
                            albums_res.map_err(|e| e.to_string()),
                        )
                    },
                    move |(bio, top_tracks, albums)| Message::ArtistProfileLoaded {
                        artist_id,
                        bio,
                        top_tracks,
                        albums,
                    },
                ));

                Task::batch(tasks)
            }
            Message::CloseArtistDetail => {
                if self.catalog.history.can_go_back() {
                    Task::done(Message::NavigateBack)
                } else {
                    self.catalog.close_artist_detail();
                    Task::none()
                }
            }
            Message::ToggleArtistTopTracksExpanded => {
                self.catalog.toggle_artist_top_tracks_expanded();
                Task::none()
            }
            Message::SelectDiscographyFilter(filter) => {
                if self.catalog.artist_discography_count(filter) > 0 {
                    self.catalog.artist_discography_filter = filter;
                }
                Task::none()
            }
            Message::ArtistProfileLoaded {
                artist_id,
                bio,
                top_tracks,
                albums,
            } => {
                if let Some(ref selected) = self.catalog.selected_artist {
                    if selected.id == artist_id {
                        let bio_text = bio.unwrap_or(None);
                        let tracks_vec = top_tracks.unwrap_or_default();
                        let albums_vec = albums.unwrap_or_default();
                        self.catalog
                            .set_artist_profile(bio_text, tracks_vec, albums_vec);
                        return self.sync_and_fetch_artist_album_covers();
                    }
                }
                Task::none()
            }

            // --- Playlists & Folders ---
            Message::LoadPlaylists => {
                self.catalog.is_loading_playlists = true;
                self.catalog.clear_error();
                let client = self.client.clone();
                Task::perform(
                    async move {
                        client
                            .get_all_folder_items("root")
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::PlaylistsLoaded,
                )
            }
            Message::PlaylistsLoaded(result) => {
                self.catalog.is_loading_playlists = false;
                match result {
                    Ok(items) => {
                        self.catalog.set_collection_playlists(items);
                        return self.sync_and_fetch_playlist_covers();
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to load playlists: {err}"));
                    }
                }
                Task::none()
            }
            Message::SelectPlaylist(playlist) => {
                let route = ViewRoute::PlaylistDetail(Box::new(playlist));
                self.catalog.history.navigate_to(route.clone());
                self.apply_route(route)
            }
            Message::ClosePlaylistDetail => {
                if self.catalog.history.can_go_back() {
                    Task::done(Message::NavigateBack)
                } else {
                    self.catalog.close_playlist_detail();
                    self.apply_route(ViewRoute::Collection(CollectionTab::Playlists))
                }
            }
            Message::SelectFolder(folder) => {
                let route = ViewRoute::FolderDetail(Box::new(folder));
                self.catalog.history.navigate_to(route.clone());
                self.apply_route(route)
            }
            Message::CloseFolderDetail => {
                if self.catalog.history.can_go_back() {
                    Task::done(Message::NavigateBack)
                } else {
                    self.catalog.close_folder_detail();
                    self.apply_route(ViewRoute::Collection(CollectionTab::Playlists))
                }
            }
            Message::PlaylistsScrolled(viewport) => {
                let offset_y = viewport.absolute_offset().y;
                let viewport_h = viewport.bounds().height;
                self.catalog.playlists_scroll_y = offset_y;
                self.catalog.playlists_viewport_height = viewport_h;

                self.catalog.playlists_scroll_generation =
                    self.catalog.playlists_scroll_generation.wrapping_add(1);
                let current_gen = self.catalog.playlists_scroll_generation;

                Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        current_gen
                    },
                    Message::PlaylistsScrollDebounceTick,
                )
            }
            Message::PlaylistsScrollDebounceTick(gen) => {
                if gen == self.catalog.playlists_scroll_generation {
                    self.sync_and_fetch_playlist_covers()
                } else {
                    Task::none()
                }
            }
            Message::PlaylistCardHovered(uuid) => {
                self.catalog.hovered_playlist_id = uuid;
                Task::none()
            }
            Message::PlayPlaylist(playlist) => {
                if self.catalog.selected_playlist.as_ref().map(|p| &p.uuid) == Some(&playlist.uuid)
                    && !self.catalog.playlist_tracks.is_empty()
                {
                    self.playback.queue.set_context_label(Some(playlist.title));
                    self.playback
                        .queue
                        .set_tracks(self.catalog.playlist_tracks.clone(), Some(0));
                    if let Some(first) = self.playback.queue.current_track().cloned() {
                        return self.play_resolved_track(first);
                    }
                } else {
                    let client = self.client.clone();
                    let playlist_uuid = playlist.uuid.clone();
                    let playlist_uuid_fetch = playlist_uuid.clone();
                    return Task::perform(
                        async move {
                            client
                                .get_playlist_tracks(&playlist_uuid_fetch)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        move |res| Message::PlaylistTracksLoadedForPlay {
                            playlist_uuid: playlist_uuid.clone(),
                            result: res,
                        },
                    );
                }
                Task::none()
            }
            Message::ShufflePlaylist(playlist) => {
                if self.catalog.selected_playlist.as_ref().map(|p| &p.uuid) == Some(&playlist.uuid)
                    && !self.catalog.playlist_tracks.is_empty()
                {
                    let tracks = self.catalog.playlist_tracks.clone();
                    self.playback.queue.set_context_label(Some(playlist.title));
                    if let Some(first) = self.playback.queue.play_shuffled(tracks).cloned() {
                        return self.play_resolved_track(first);
                    }
                } else {
                    let client = self.client.clone();
                    let playlist_uuid = playlist.uuid.clone();
                    let playlist_uuid_fetch = playlist_uuid.clone();
                    return Task::perform(
                        async move {
                            client
                                .get_playlist_tracks(&playlist_uuid_fetch)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        move |res| Message::PlaylistTracksLoadedForShuffle {
                            playlist_uuid: playlist_uuid.clone(),
                            result: res,
                        },
                    );
                }
                Task::none()
            }
            Message::PlaylistTracksLoadedForPlay {
                playlist_uuid,
                result,
            } => {
                match result {
                    Ok(tracks) => {
                        if tracks.is_empty() {
                            self.catalog
                                .set_error("This playlist has no tracks.".to_string());
                            return Task::none();
                        }
                        if self.catalog.selected_playlist.as_ref().map(|p| &p.uuid)
                            == Some(&playlist_uuid)
                        {
                            self.catalog.set_playlist_tracks(tracks.clone());
                        }
                        let label = self
                            .catalog
                            .selected_playlist
                            .as_ref()
                            .filter(|p| p.uuid == playlist_uuid)
                            .map(|p| p.title.clone());
                        self.playback.queue.set_context_label(label);
                        self.playback.queue.set_tracks(tracks, Some(0));
                        if let Some(first) = self.playback.queue.current_track().cloned() {
                            return self.play_resolved_track(first);
                        }
                    }
                    Err(err) => {
                        self.catalog.set_error(format!(
                            "Failed to load playlist tracks for playback: {err}"
                        ));
                    }
                }
                Task::none()
            }
            Message::PlaylistTracksLoadedForShuffle {
                playlist_uuid,
                result,
            } => {
                match result {
                    Ok(tracks) => {
                        if tracks.is_empty() {
                            self.catalog
                                .set_error("This playlist has no tracks.".to_string());
                            return Task::none();
                        }
                        if self.catalog.selected_playlist.as_ref().map(|p| &p.uuid)
                            == Some(&playlist_uuid)
                        {
                            self.catalog.set_playlist_tracks(tracks.clone());
                        }
                        let label = self
                            .catalog
                            .selected_playlist
                            .as_ref()
                            .filter(|p| p.uuid == playlist_uuid)
                            .map(|p| p.title.clone());
                        self.playback.queue.set_context_label(label);
                        if let Some(first) = self.playback.queue.play_shuffled(tracks).cloned() {
                            return self.play_resolved_track(first);
                        }
                    }
                    Err(err) => {
                        self.catalog.set_error(format!(
                            "Failed to load playlist tracks for shuffle: {err}"
                        ));
                    }
                }
                Task::none()
            }
            Message::PlaylistAddToQueue(playlist) => {
                if self.catalog.selected_playlist.as_ref().map(|p| &p.uuid) == Some(&playlist.uuid)
                    && !self.catalog.playlist_tracks.is_empty()
                {
                    let tracks = self.catalog.playlist_tracks.clone();
                    return self.apply_manual_queue_tracks(tracks, false);
                }
                let client = self.client.clone();
                let playlist_uuid = playlist.uuid.clone();
                let playlist_uuid_fetch = playlist_uuid.clone();
                Task::perform(
                    async move {
                        client
                            .get_playlist_tracks(&playlist_uuid_fetch)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |res| Message::PlaylistTracksLoadedForQueue {
                        playlist_uuid: playlist_uuid.clone(),
                        result: res,
                    },
                )
            }
            Message::PlaylistTracksLoadedForQueue {
                playlist_uuid: _,
                result,
            } => {
                match result {
                    Ok(tracks) => {
                        if tracks.is_empty() {
                            self.catalog
                                .set_error("This playlist has no tracks.".to_string());
                            return Task::none();
                        }
                        return self.apply_manual_queue_tracks(tracks, false);
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to load playlist tracks for queue: {err}"));
                    }
                }
                Task::none()
            }
            Message::PlayPlaylistTrack {
                playlist,
                track,
                index,
            } => {
                let playlist_title = playlist.title.clone();
                if self.catalog.selected_playlist.as_ref().map(|p| &p.uuid) != Some(&playlist.uuid)
                {
                    self.catalog.select_playlist(*playlist);
                }
                self.playback.queue.set_context_label(Some(playlist_title));
                self.playback
                    .queue
                    .set_tracks(self.catalog.playlist_tracks.clone(), Some(index));
                self.play_resolved_track(track)
            }
            Message::PlaylistTracksLoaded {
                playlist_uuid,
                result,
            } => {
                self.catalog.is_loading_playlist_tracks = false;
                if self.catalog.selected_playlist.as_ref().map(|p| &p.uuid) == Some(&playlist_uuid)
                {
                    match result {
                        Ok(tracks) => self.catalog.set_playlist_tracks(tracks),
                        Err(err) => {
                            self.catalog
                                .set_error(format!("Failed to load playlist tracks: {err}"));
                        }
                    }
                }
                Task::none()
            }
            Message::FolderItemsLoaded { folder_id, result } => {
                self.catalog.is_loading_folder_items = false;
                if self.catalog.selected_folder.as_ref().map(|f| &f.id) == Some(&folder_id) {
                    match result {
                        Ok(items) => {
                            self.catalog.set_folder_items(items);
                            return self.sync_and_fetch_playlist_covers();
                        }
                        Err(err) => {
                            self.catalog
                                .set_error(format!("Failed to load folder items: {err}"));
                        }
                    }
                }
                Task::none()
            }
            Message::PlaylistCoverLoaded {
                playlist_uuid,
                outcome,
            } => {
                self.catalog
                    .in_flight_playlist_covers
                    .remove(&playlist_uuid);
                match outcome {
                    CoverLoadOutcome::Loaded(w, h, pixels) => {
                        if self.catalog.is_playlist_cover_needed(&playlist_uuid) {
                            let handle = iced::widget::image::Handle::from_rgba(w, h, pixels);
                            self.catalog.playlist_covers.insert(playlist_uuid, handle);
                        }
                    }
                    CoverLoadOutcome::Cancelled => {
                        if self.catalog.is_playlist_cover_needed(&playlist_uuid)
                            && !self.catalog.playlist_covers.contains_key(&playlist_uuid)
                        {
                            return self.sync_and_fetch_playlist_covers();
                        }
                    }
                    CoverLoadOutcome::Failed => {
                        self.catalog.failed_playlist_covers.insert(playlist_uuid);
                    }
                }
                Task::none()
            }
            Message::SelectPlaylistSort(col) => {
                self.catalog.select_playlist_sort(col);
                self.catalog.close_playlist_sort_menu();
                self.persist_settings(true);
                self.sync_and_fetch_playlist_covers()
            }
            Message::TogglePlaylistSortMenu => {
                self.catalog.toggle_playlist_sort_menu();
                Task::none()
            }
            Message::ClosePlaylistSortMenu => {
                self.catalog.close_playlist_sort_menu();
                Task::none()
            }
            Message::PlaylistSearchInputChanged(query) => {
                self.catalog.playlist_search_query = query;
                self.sync_and_fetch_playlist_covers()
            }
            Message::ClearPlaylistSearch => {
                self.catalog.playlist_search_query.clear();
                self.sync_and_fetch_playlist_covers()
            }
            Message::PlaylistTrackSearchInputChanged(query) => {
                self.catalog.playlist_track_search_query = query;
                Task::none()
            }
            Message::ClearPlaylistTrackSearch => {
                self.catalog.playlist_track_search_query.clear();
                Task::none()
            }
            Message::SortPlaylistTracks(col) => {
                self.catalog.sort_playlist_tracks(col);
                Task::none()
            }
            Message::ToggleNewMenu => {
                self.catalog.toggle_new_menu();
                Task::none()
            }
            Message::CloseNewMenu => {
                self.catalog.close_new_menu();
                Task::none()
            }
            Message::PromptCreatePlaylist => {
                self.catalog.prompt_create_playlist();
                Task::none()
            }
            Message::PromptCreateFolder => {
                self.catalog.prompt_create_folder();
                Task::none()
            }
            Message::CloseCreateModal => {
                self.catalog.close_create_modal();
                Task::none()
            }
            Message::NewPlaylistTitleChanged(title) => {
                self.catalog.new_playlist_title = title;
                Task::none()
            }
            Message::NewPlaylistDescriptionChanged(desc) => {
                self.catalog.new_playlist_description = desc;
                Task::none()
            }
            Message::NewFolderNameChanged(name) => {
                self.catalog.new_folder_name = name;
                Task::none()
            }
            Message::CreatePlaylistSubmitted => {
                let title = self.catalog.new_playlist_title.trim().to_string();
                if title.is_empty() {
                    return Task::none();
                }
                let desc = if self.catalog.new_playlist_description.trim().is_empty() {
                    None
                } else {
                    Some(self.catalog.new_playlist_description.trim().to_string())
                };
                let pending_target = self.catalog.pending_playlist_add_target.take();
                self.catalog.close_create_modal();
                let client = self.client.clone();
                Task::perform(
                    async move {
                        client
                            .create_playlist(&title, desc.as_deref().unwrap_or(""))
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |result| Message::PlaylistCreated {
                        pending_target: pending_target.clone(),
                        result,
                    },
                )
            }
            Message::CreateFolderSubmitted => {
                let name = self.catalog.new_folder_name.trim().to_string();
                if name.is_empty() {
                    return Task::none();
                }
                self.catalog.close_create_modal();
                let client = self.client.clone();
                Task::perform(
                    async move { client.create_folder(&name).await.map_err(|e| e.to_string()) },
                    Message::FolderCreated,
                )
            }
            Message::PlaylistCreated {
                pending_target,
                result,
            } => {
                match result {
                    Ok(playlist) => {
                        self.catalog
                            .collection_playlists
                            .insert(0, PlaylistItem::Playlist(playlist.clone()));
                        self.catalog.total_collection_playlists += 1;
                        self.catalog.user_playlists.insert(0, playlist.clone());
                        self.catalog.sort_user_playlists_by_recency();

                        if let Some(target) = pending_target {
                            return Task::done(Message::AddTracksToPlaylist {
                                playlist_uuid: playlist.uuid,
                                playlist_title: playlist.title,
                                track_ids: target.track_ids,
                                allow_duplicates: false,
                            });
                        }

                        return Task::done(Message::SelectPlaylist(playlist));
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to create playlist: {err}"));
                    }
                }
                Task::none()
            }
            Message::FolderCreated(res) => {
                match res {
                    Ok(()) => {
                        return Task::done(Message::LoadPlaylists);
                    }
                    Err(err) => {
                        self.catalog
                            .set_error(format!("Failed to create folder: {err}"));
                    }
                }
                Task::none()
            }

            Message::WindowResized(width, height) => {
                self.settings.window_width = width;
                self.settings.window_height = height;
                self.persist_settings(false);

                self.catalog.window_width = width;
                self.catalog.albums_viewport_height = height;
                self.catalog.artists_viewport_height = height;
                self.catalog.playlists_viewport_height = height;
                self.catalog.search.viewport_height = (height - 200.0).max(300.0);
                self.catalog.tracks_viewport_height = (height - 200.0).max(300.0);
                self.catalog.queue_viewport_height = (height - 200.0).max(300.0);
                if self.catalog.is_queue_open {
                    return self.sync_and_fetch_queue_covers();
                } else if self.catalog.current_tab == NavTab::Collection {
                    if self.catalog.collection_tab == CollectionTab::Albums
                        && self.catalog.selected_album.is_none()
                    {
                        return self.sync_and_fetch_album_covers();
                    } else if self.catalog.collection_tab == CollectionTab::Artists
                        && self.catalog.selected_artist.is_none()
                    {
                        return self.sync_and_fetch_artist_covers();
                    } else if self.catalog.collection_tab == CollectionTab::Playlists
                        && self.catalog.selected_playlist.is_none()
                    {
                        return self.sync_and_fetch_playlist_covers();
                    }
                } else if self.catalog.current_tab == NavTab::Search {
                    return self.sync_and_fetch_search_covers();
                }
                Task::none()
            }
            Message::WindowMoved(x, y) => {
                self.settings.window_x = Some(x);
                self.settings.window_y = Some(y);
                self.persist_settings(false);
                Task::none()
            }
            Message::WindowCloseRequested => {
                self.persist_settings_sync();
                self.persist_queue_sync();
                let _ = self.player.try_send(audio::AudioCommand::Stop);
                iced::exit()
            }

            // --- Playback Controls ---
            Message::PlayTrack(track) => {
                let track = if let Some(fav) = self
                    .catalog
                    .favorite_tracks
                    .iter()
                    .find(|ft| ft.id == track.id)
                {
                    fav.clone()
                } else {
                    track
                };

                let track_in_artist_top = if self.catalog.selected_artist.is_some() {
                    self.catalog
                        .artist_top_tracks
                        .iter()
                        .position(|t| t.id == track.id)
                } else {
                    None
                };
                let track_in_album = self
                    .catalog
                    .album_tracks
                    .iter()
                    .position(|t| t.id == track.id);
                let track_in_playlist = if self.catalog.selected_playlist.is_some() {
                    self.catalog
                        .playlist_tracks
                        .iter()
                        .position(|t| t.id == track.id)
                } else {
                    None
                };
                let track_in_favorites = self
                    .catalog
                    .favorite_tracks
                    .iter()
                    .position(|t| t.id == track.id);
                let search_results = if !self.catalog.track_search_query.trim().is_empty() {
                    self.catalog
                        .search_compact_tracks(&self.catalog.track_search_query)
                } else {
                    Vec::new()
                };
                let track_in_search = search_results.iter().position(|t| t.id == track.id);

                let track_in_search_catalog = if self.catalog.current_tab == NavTab::Search {
                    let source_tracks: Vec<Track> =
                        if self.catalog.search.active_tab == SearchTab::All {
                            self.catalog
                                .search
                                .all_items
                                .iter()
                                .filter_map(|item| match item {
                                    crate::state::SearchItem::Track(t) => Some(t.clone()),
                                    _ => None,
                                })
                                .collect()
                        } else {
                            self.catalog.search.tracks.clone()
                        };
                    source_tracks
                        .iter()
                        .position(|t| t.id == track.id)
                        .map(|pos| (source_tracks, pos))
                } else {
                    None
                };

                if let Some((search_queue, pos)) = track_in_search_catalog {
                    self.playback.queue.set_context_label(Some("Search".into()));
                    if self.playback.queue.tracks() != search_queue.as_slice() {
                        self.playback.queue.set_tracks(search_queue, Some(pos));
                    } else {
                        self.playback.queue.play_index(pos);
                    }
                } else if let Some(pos) = track_in_artist_top {
                    let label = self
                        .catalog
                        .selected_artist
                        .as_ref()
                        .map(|a| a.name.clone());
                    self.playback.queue.set_context_label(label);
                    if self.playback.queue.tracks() != self.catalog.artist_top_tracks.as_slice() {
                        self.playback
                            .queue
                            .set_tracks(self.catalog.artist_top_tracks.clone(), Some(pos));
                    } else {
                        self.playback.queue.play_index(pos);
                    }
                } else if let Some(pos) = track_in_album {
                    let label = self
                        .catalog
                        .selected_album
                        .as_ref()
                        .map(|a| a.title.clone());
                    self.playback.queue.set_context_label(label);
                    if self.playback.queue.tracks() != self.catalog.album_tracks.as_slice() {
                        self.playback
                            .queue
                            .set_tracks(self.catalog.album_tracks.clone(), Some(pos));
                    } else {
                        self.playback.queue.play_index(pos);
                    }
                } else if let Some(pos) = track_in_playlist {
                    let label = self
                        .catalog
                        .selected_playlist
                        .as_ref()
                        .map(|p| p.title.clone());
                    self.playback.queue.set_context_label(label);
                    if self.playback.queue.tracks() != self.catalog.playlist_tracks.as_slice() {
                        self.playback
                            .queue
                            .set_tracks(self.catalog.playlist_tracks.clone(), Some(pos));
                    } else {
                        self.playback.queue.play_index(pos);
                    }
                } else if let Some(pos) = track_in_search {
                    self.playback
                        .queue
                        .set_context_label(Some("Favorites".into()));
                    let queue_tracks: Vec<Track> = search_results
                        .iter()
                        .map(|t| {
                            if let Some(fav) =
                                self.catalog.favorite_tracks.iter().find(|ft| ft.id == t.id)
                            {
                                fav.clone()
                            } else {
                                t.to_track()
                            }
                        })
                        .collect();
                    self.playback.queue.set_tracks(queue_tracks, Some(pos));
                } else if let Some(pos) = track_in_favorites {
                    self.playback
                        .queue
                        .set_context_label(Some("Favorites".into()));
                    if self.playback.queue.tracks() != self.catalog.favorite_tracks.as_slice() {
                        self.playback
                            .queue
                            .set_tracks(self.catalog.favorite_tracks.clone(), Some(pos));
                    } else {
                        self.playback.queue.play_index(pos);
                    }
                } else {
                    self.playback.queue.set_context_label(None);
                    self.playback.queue.set_tracks(vec![track.clone()], Some(0));
                }

                self.play_resolved_track(track)
            }
            Message::CoverImageLoaded { track_id, decoded } => {
                if let Some(current) = self.playback.current_track() {
                    if current.id == track_id {
                        if let Some((w, h, pixels)) = decoded {
                            self.playback.cover_handle =
                                Some(iced::widget::image::Handle::from_rgba(w, h, pixels));
                        }
                    }
                }
                Task::none()
            }
            Message::StreamUrlResolved {
                track,
                generation,
                start_position,
                result,
            } => {
                if generation != self.playback.active_generation {
                    return Task::none();
                }
                if let Some(current) = self.playback.current_track() {
                    if current.id != track.id {
                        return Task::none();
                    }
                }

                match result {
                    Ok(url) => {
                        let player = self.player.clone();
                        self.playback.current_position = start_position.unwrap_or(Duration::ZERO);
                        let buffer_quality = to_audio_buffer_quality(effective_track_tier(
                            &track,
                            self.playback.quality_tier,
                        ));
                        let duration_secs = Some(track.duration);
                        let track_id = track.id;
                        tokio::spawn(async move {
                            let _ = player
                                .play_stream(
                                    track_id,
                                    generation,
                                    url,
                                    start_position,
                                    buffer_quality,
                                    duration_secs,
                                )
                                .await;
                        });
                        Task::none()
                    }
                    Err(err) => {
                        self.playback.status = PlaybackStatus::Stopped;
                        self.catalog
                            .set_error(format!("Playback stream error: {err}"));
                        Task::none()
                    }
                }
            }
            Message::PreloadUrlResolved {
                track,
                generation,
                quality,
                is_repeat_once,
                result,
            } => {
                let matches_pending = self.playback.preload.as_ref().is_some_and(|p| {
                    p.generation == generation
                        && p.track.id == track.id
                        && p.is_repeat_once == is_repeat_once
                });
                if !matches_pending || !self.settings.gapless_playback {
                    return Task::none();
                }

                match result {
                    Ok(url) => {
                        if let Some(ref mut p) = self.playback.preload {
                            p.resolved_url = Some(url.clone());
                        }
                        let player = self.player.clone();
                        let buffer_quality = to_audio_buffer_quality(quality);
                        let duration_secs = Some(track.duration);
                        let track_id = track.id;
                        tokio::spawn(async move {
                            let _ = player
                                .preload_next(
                                    track_id,
                                    generation,
                                    url,
                                    buffer_quality,
                                    duration_secs,
                                )
                                .await;
                        });
                    }
                    Err(err) => {
                        tracing::warn!(
                            "Gapless preload URL resolution failed for track {}: {err}",
                            track.id
                        );
                        self.playback.preload = None;
                    }
                }
                Task::none()
            }
            Message::PreloadCoverLoaded {
                track_id,
                generation,
                decoded,
            } => {
                if let Some(ref mut p) = self.playback.preload {
                    if p.generation == generation && p.track.id == track_id {
                        if let Some((w, h, pixels)) = decoded {
                            p.cover_handle =
                                Some(iced::widget::image::Handle::from_rgba(w, h, pixels));
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleQuality => {
                let next_tier = self.playback.cycle_quality_tier();
                self.apply_quality_tier(next_tier)
            }
            Message::StreamSwapped(result) => {
                if let Err(err) = result {
                    self.catalog
                        .set_error(format!("Failed to switch audio quality: {err}"));
                }
                Task::none()
            }
            Message::TogglePlayPause => {
                let player = self.player.clone();
                match self.playback.status {
                    PlaybackStatus::Playing => {
                        self.playback.status = PlaybackStatus::Paused;
                        self.sync_os_media(false, true);
                        self.persist_settings(true);
                        tokio::spawn(async move {
                            let _ = player.pause().await;
                        });
                        Task::none()
                    }
                    PlaybackStatus::Paused => {
                        tokio::spawn(async move {
                            let _ = player.resume().await;
                        });
                        Task::none()
                    }
                    PlaybackStatus::Stopped => {
                        if let Some(track) = self.playback.current_track().cloned() {
                            let saved_pos = self.playback.current_position;
                            let start_position = (saved_pos > Duration::ZERO
                                && saved_pos < Duration::from_secs(track.duration))
                            .then_some(saved_pos);
                            self.start_track_stream(track, start_position, true)
                        } else if let Some(first) = self.catalog.favorite_tracks.first() {
                            Task::done(Message::PlayTrack(first.clone()))
                        } else {
                            Task::none()
                        }
                    }
                    _ => Task::none(),
                }
            }
            Message::Seek(pos) => {
                self.playback.current_position = pos;
                self.persist_settings(true);
                if self.playback.status != PlaybackStatus::Stopped {
                    self.playback.status = PlaybackStatus::Buffering;
                    self.sync_os_media(false, true);
                    let player = self.player.clone();
                    tokio::spawn(async move {
                        let _ = player.seek(pos).await;
                    });
                    return self.reconcile_preload_after_seek(pos);
                }
                self.sync_os_media(false, true);
                Task::none()
            }
            Message::SeekPreview(pos) => {
                self.playback.current_position = pos;
                self.playback.is_seeking = true;
                Task::none()
            }
            Message::SeekRelease => {
                self.playback.is_seeking = false;
                let pos = self.playback.current_position;
                self.persist_settings(true);
                if self.playback.status != PlaybackStatus::Stopped {
                    self.playback.status = PlaybackStatus::Buffering;
                    self.sync_os_media(false, true);
                    let player = self.player.clone();
                    tokio::spawn(async move {
                        let _ = player.seek(pos).await;
                    });
                    return self.reconcile_preload_after_seek(pos);
                }
                self.sync_os_media(false, true);
                Task::none()
            }
            Message::SetVolume(vol) => {
                self.playback.is_muted = false;
                self.playback.set_volume(vol);
                self.sync_os_media_volume();
                self.persist_settings(false);
                let player = self.player.clone();
                let clamped = self.playback.volume;
                tokio::spawn(async move {
                    let _ = player.set_volume(clamped).await;
                });
                Task::none()
            }
            Message::ToggleMute => {
                let target = self.playback.toggle_mute();
                self.sync_os_media_volume();
                self.persist_settings(true);
                let player = self.player.clone();
                tokio::spawn(async move {
                    let _ = player.set_volume(target).await;
                });
                Task::none()
            }
            Message::ToggleShuffle => {
                self.playback.queue.toggle_shuffle();
                self.persist_settings(true);
                self.persist_queue_async();
                self.reconcile_preload()
            }
            Message::ToggleRepeat => {
                self.playback.queue.cycle_repeat();
                self.persist_settings(true);
                self.persist_queue_async();
                self.reconcile_preload()
            }
            Message::NextTrack => {
                let prev_cover_url = self.playback.current_track().and_then(|t| t.cover_url(160));
                if let Some(next_track) = self.playback.queue.advance_next(false).cloned() {
                    let effective_tier =
                        effective_track_tier(&next_track, self.playback.quality_tier);
                    let can_promote = self.playback.preload.as_ref().is_some_and(|p| {
                        p.audio_ready
                            && !p.is_repeat_once
                            && p.track.id == next_track.id
                            && p.quality == effective_tier
                            && p.resolved_url.is_some()
                    });

                    if can_promote {
                        if let Some(p) = self.playback.preload.take() {
                            return self.promote_preloaded_track(next_track, p, prev_cover_url);
                        }
                    }
                    return self.play_resolved_track(next_track);
                }
                Task::none()
            }
            Message::PreviousTrack => {
                if let Some(prev_track) = self.playback.queue.advance_previous().cloned() {
                    return self.play_resolved_track(prev_track);
                }
                Task::none()
            }

            // --- Audio Thread Events ---
            Message::AudioEventReceived(event) => match event {
                AudioEvent::Position {
                    generation,
                    position,
                } => {
                    if generation == self.playback.active_generation
                        && !self.playback.is_seeking
                        && self.playback.status != PlaybackStatus::Buffering
                    {
                        self.playback.update_position(position);
                        let now = std::time::Instant::now();
                        let should_save = self
                            .last_position_save
                            .map(|last| now.duration_since(last) >= Duration::from_secs(5))
                            .unwrap_or(true);
                        if should_save {
                            self.last_position_save = Some(now);
                            self.persist_settings(true);
                        }
                        self.sync_os_media(false, false);
                    }
                    Task::none()
                }
                AudioEvent::StateChanged(status) => {
                    self.playback.status = status;
                    self.sync_os_media(false, true);
                    Task::none()
                }
                AudioEvent::ReadyForPreload { for_generation } => {
                    if for_generation == self.playback.active_generation
                        && self.settings.gapless_playback
                    {
                        self.playback.preload_window_open = true;
                        return self.reconcile_preload();
                    }
                    Task::none()
                }
                AudioEvent::PreloadReady {
                    track_id,
                    generation,
                } => {
                    if let Some(ref mut p) = self.playback.preload {
                        if p.generation == generation && p.track.id == track_id {
                            p.audio_ready = true;
                        }
                    }
                    Task::none()
                }
                AudioEvent::PreloadFailed {
                    track_id,
                    generation,
                    reason,
                } => {
                    if self
                        .playback
                        .preload
                        .as_ref()
                        .is_some_and(|p| p.generation == generation && p.track.id == track_id)
                    {
                        tracing::warn!("Gapless preload failed for track {track_id}: {reason}");
                        self.playback.preload = None;
                    }
                    Task::none()
                }
                AudioEvent::GaplessTransition {
                    from_generation,
                    to_generation,
                    track_id,
                } => {
                    if from_generation != self.playback.active_generation {
                        return Task::none();
                    }
                    let expected_next_matches = self
                        .playback
                        .queue
                        .peek_next(true)
                        .is_some_and(|t| t.id == track_id);
                    if !expected_next_matches {
                        tracing::warn!(
                            "Gapless transition track {track_id} did not match queue head"
                        );
                        return Task::none();
                    }

                    let prev_cover_url =
                        self.playback.current_track().and_then(|t| t.cover_url(160));
                    let Some(next_track) = self.playback.queue.advance_next(true).cloned() else {
                        return Task::none();
                    };

                    let preload_opt = self
                        .playback
                        .preload
                        .take()
                        .filter(|p| p.generation == to_generation && p.track.id == track_id);

                    self.playback.active_generation = to_generation;
                    self.playback.preload_window_open = false;
                    self.playback.current_position = Duration::ZERO;
                    self.playback.reset_position_throttle();
                    self.playback.status = PlaybackStatus::Playing;
                    self.catalog.clear_error();
                    self.last_position_save = Some(std::time::Instant::now());
                    self.sync_os_media(true, true);
                    self.persist_settings(true);
                    self.persist_queue_async();

                    let next_cover_url = next_track.cover_url(160);
                    let cover_task =
                        if let Some(preloaded_cover) = preload_opt.and_then(|p| p.cover_handle) {
                            self.playback.cover_handle = Some(preloaded_cover);
                            Task::none()
                        } else if next_cover_url != prev_cover_url {
                            self.playback.cover_handle = None;
                            next_cover_url
                                .map(|url| {
                                    fetch_playback_cover_task(
                                        self.client.http().clone(),
                                        next_track.id,
                                        url,
                                    )
                                })
                                .unwrap_or_else(Task::none)
                        } else {
                            Task::none()
                        };

                    if self.catalog.is_queue_open {
                        Task::batch([cover_task, self.sync_and_fetch_queue_covers()])
                    } else {
                        cover_task
                    }
                }
                AudioEvent::TrackEnded { generation } => {
                    if generation != self.playback.active_generation {
                        return Task::none();
                    }
                    self.playback.status = PlaybackStatus::Stopped;
                    self.playback.current_position = Duration::ZERO;
                    self.playback.preload_window_open = false;
                    self.playback.preload = None;
                    if let Some(next_track) = self.playback.queue.advance_next(true).cloned() {
                        return self.play_resolved_track(next_track);
                    }
                    self.playback.queue.clear_finished();
                    self.playback.cover_handle = None;
                    self.sync_os_media(false, true);
                    self.persist_settings(true);
                    self.persist_queue_async();
                    Task::none()
                }
                AudioEvent::OutputDevicesUpdated {
                    devices,
                    default_device_name,
                    active,
                } => {
                    self.playback.available_output_devices = devices;
                    self.playback.default_output_device_name = default_device_name;
                    self.playback.active_output_device = active;
                    Task::none()
                }
                AudioEvent::OutputDeviceDisconnected { paused } => {
                    if paused {
                        self.playback.status = PlaybackStatus::Paused;
                        self.sync_os_media(false, true);
                        self.persist_settings(true);
                    }
                    Task::none()
                }
                AudioEvent::ResumeNeedsUrlReload { track_id, position } => {
                    if let Some(track) = self.playback.current_track().cloned() {
                        if track.id == track_id {
                            return self.start_track_stream(track, Some(position), true);
                        }
                    }
                    Task::none()
                }
                AudioEvent::Error(err) => {
                    self.catalog.set_error(err);
                    self.playback.status = PlaybackStatus::Stopped;
                    self.playback.preload_window_open = false;
                    self.playback.preload = None;
                    self.sync_os_media(false, true);
                    Task::none()
                }
            },

            // --- Playback Queue View & Reordering ---
            Message::ToggleQueueView => {
                self.catalog.close_track_context_menu();
                if self.catalog.is_queue_open {
                    if self.catalog.history.can_go_back() {
                        Task::done(Message::NavigateBack)
                    } else {
                        self.apply_route(ViewRoute::Collection(self.catalog.collection_tab))
                    }
                } else {
                    self.catalog.history.navigate_to(ViewRoute::Queue);
                    self.apply_route(ViewRoute::Queue)
                }
            }
            Message::QueueScrolled(viewport) => {
                self.catalog.queue_scroll_y = viewport.absolute_offset().y;
                self.catalog.queue_viewport_height = viewport.bounds().height;
                self.catalog.queue_max_scroll_y =
                    (viewport.content_bounds().height - viewport.bounds().height).max(0.0);
                if let Some(ref mut drag) = self.catalog.queue_drag {
                    drag.recompute_target_index(
                        self.catalog.queue_scroll_y,
                        views::queue::QUEUE_CARD_STRIDE,
                    );
                }
                self.sync_and_fetch_queue_covers()
            }
            Message::QueuePlayItem { section, index } => {
                let target = match section {
                    crate::state::QueueSection::Manual => {
                        self.playback.queue.play_manual_at(index).cloned()
                    }
                    crate::state::QueueSection::Context => {
                        self.playback.queue.play_context_upcoming(index).cloned()
                    }
                };
                if let Some(track) = target {
                    return self.play_resolved_track(track);
                }
                Task::none()
            }
            Message::QueueRemoveItem { section, index } => {
                let removed = match section {
                    crate::state::QueueSection::Manual => self.playback.queue.remove_manual(index),
                    crate::state::QueueSection::Context => {
                        self.playback.queue.remove_context_upcoming(index)
                    }
                };
                if removed {
                    self.persist_queue_async();
                    return Task::batch([
                        self.sync_and_fetch_queue_covers(),
                        self.reconcile_preload(),
                    ]);
                }
                self.sync_and_fetch_queue_covers()
            }
            Message::QueueClearManual => {
                self.playback.queue.clear_manual();
                self.persist_queue_async();
                Task::batch([self.sync_and_fetch_queue_covers(), self.reconcile_preload()])
            }
            Message::QueueClearUpcoming => {
                self.playback.queue.clear_upcoming();
                self.persist_queue_async();
                Task::batch([self.sync_and_fetch_queue_covers(), self.reconcile_preload()])
            }
            Message::QueueDragStart {
                section,
                index,
                start_y,
                current_y,
            } => {
                let section_len = match section {
                    crate::state::QueueSection::Manual => {
                        self.playback.queue.manual_upcoming().len()
                    }
                    crate::state::QueueSection::Context => {
                        self.playback.queue.context_upcoming().len()
                    }
                };
                if index < section_len && section_len > 1 {
                    self.catalog.queue_drag_settle = None;
                    let mut drag = crate::state::QueueDragState {
                        section,
                        from_index: index,
                        target_index: index,
                        start_y,
                        current_y,
                        start_scroll_y: self.catalog.queue_scroll_y,
                        section_len,
                    };
                    drag.recompute_target_index(
                        self.catalog.queue_scroll_y,
                        views::queue::QUEUE_CARD_STRIDE,
                    );
                    self.catalog.queue_drag = Some(drag);
                }
                Task::none()
            }
            Message::QueueDragMoved(cursor_y) => {
                if let Some(ref mut drag) = self.catalog.queue_drag {
                    drag.current_y = cursor_y;
                    drag.recompute_target_index(
                        self.catalog.queue_scroll_y,
                        views::queue::QUEUE_CARD_STRIDE,
                    );
                }
                Task::none()
            }
            Message::QueueDragAutoScroll(delta_y) => {
                if self.catalog.queue_drag.is_some() && delta_y.abs() > f32::EPSILON {
                    let estimated_max = views::queue::estimate_queue_max_scroll_y(
                        self.playback.current_track().is_some(),
                        self.playback.queue.manual_upcoming().len(),
                        self.playback.queue.context_upcoming().len(),
                        self.catalog.queue_viewport_height,
                    );
                    let max_scroll = if self.catalog.queue_max_scroll_y > 0.0 {
                        self.catalog.queue_max_scroll_y
                    } else {
                        estimated_max
                    };
                    let prev_scroll = self.catalog.queue_scroll_y;
                    let next_scroll = (prev_scroll + delta_y).clamp(0.0, max_scroll);
                    let applied_delta = next_scroll - prev_scroll;
                    if applied_delta.abs() > 0.05 {
                        self.catalog.queue_scroll_y = next_scroll;
                        if let Some(ref mut drag) = self.catalog.queue_drag {
                            drag.recompute_target_index(
                                self.catalog.queue_scroll_y,
                                views::queue::QUEUE_CARD_STRIDE,
                            );
                        }
                        let scroll_task = iced::widget::scrollable::scroll_by(
                            iced::widget::scrollable::Id::new(views::queue::QUEUE_SCROLLABLE_ID),
                            iced::widget::scrollable::AbsoluteOffset {
                                x: 0.0,
                                y: applied_delta,
                            },
                        );
                        return Task::batch(vec![scroll_task, self.sync_and_fetch_queue_covers()]);
                    }
                }
                Task::none()
            }
            Message::QueueDragEnd => {
                if let Some(drag) = self.catalog.queue_drag.take() {
                    let clamped_y = drag.clamped_offset_y(
                        self.catalog.queue_scroll_y,
                        views::queue::QUEUE_CARD_STRIDE,
                    );
                    let moved = drag.from_index != drag.target_index;
                    let target_slot_delta = (drag.target_index as f32 - drag.from_index as f32)
                        * views::queue::QUEUE_CARD_STRIDE;
                    let residual_y = clamped_y - target_slot_delta;
                    if residual_y.abs() > 0.5 || moved {
                        self.catalog.queue_drag_settle_gen =
                            self.catalog.queue_drag_settle_gen.wrapping_add(1);
                        self.catalog.queue_drag_settle = Some(crate::state::QueueDragSettle {
                            generation: self.catalog.queue_drag_settle_gen,
                            section: drag.section,
                            landed_index: drag.target_index,
                            initial_offset_y: residual_y,
                            reset_sibling_offsets: moved,
                        });
                    }
                    if moved {
                        match drag.section {
                            crate::state::QueueSection::Manual => {
                                self.playback
                                    .queue
                                    .move_manual(drag.from_index, drag.target_index);
                            }
                            crate::state::QueueSection::Context => {
                                self.playback
                                    .queue
                                    .move_context_upcoming(drag.from_index, drag.target_index);
                            }
                        }
                        self.persist_queue_async();
                        return Task::batch([
                            self.sync_and_fetch_queue_covers(),
                            self.reconcile_preload(),
                        ]);
                    }
                }
                Task::none()
            }
            Message::QueueDragCancel => {
                if let Some(drag) = self.catalog.queue_drag.take() {
                    let clamped_y = drag.clamped_offset_y(
                        self.catalog.queue_scroll_y,
                        views::queue::QUEUE_CARD_STRIDE,
                    );
                    if clamped_y.abs() > 0.5 {
                        self.catalog.queue_drag_settle_gen =
                            self.catalog.queue_drag_settle_gen.wrapping_add(1);
                        self.catalog.queue_drag_settle = Some(crate::state::QueueDragSettle {
                            generation: self.catalog.queue_drag_settle_gen,
                            section: drag.section,
                            landed_index: drag.from_index,
                            initial_offset_y: clamped_y,
                            reset_sibling_offsets: false,
                        });
                    }
                }
                Task::none()
            }

            // --- Track & Album Context Menus & Playlist Additions ---
            Message::OpenTrackContextMenu { track, position } => {
                self.catalog.open_track_context_menu(track, position);
                self.ensure_user_playlists_task()
            }
            Message::OpenPlaybackTrackMenu { track, position } => {
                self.catalog.open_playback_track_menu(track, position);
                self.ensure_user_playlists_task()
            }
            Message::OpenAlbumMoreMenu { album, position } => {
                let tracks = if self
                    .catalog
                    .selected_album
                    .as_ref()
                    .is_some_and(|selected| selected.id == album.id)
                {
                    self.catalog.album_tracks.clone()
                } else {
                    Vec::new()
                };
                self.catalog.open_album_more_menu(album, tracks, position);
                self.ensure_user_playlists_task()
            }
            Message::CloseTrackContextMenu => {
                self.catalog.close_track_context_menu();
                Task::none()
            }
            Message::TrackContextMenuPlayNext(track) => {
                self.catalog.close_track_context_menu();
                self.apply_manual_queue_tracks(vec![track], true)
            }
            Message::TrackContextMenuAddToQueue(track) => {
                self.catalog.close_track_context_menu();
                self.apply_manual_queue_tracks(vec![track], false)
            }
            Message::TrackContextMenuToggleCollection(track) => {
                self.catalog.close_track_context_menu();
                Task::done(Message::ToggleFavoriteTrack(track.id))
            }
            Message::TrackContextMenuGoToAlbum(track) => {
                self.catalog.close_track_context_menu();
                if let Some(mut album) = track.album {
                    if album.artists.is_empty() {
                        album.artists = track.artists.clone();
                    }
                    if album.artist.is_none() {
                        album.artist = track.artist.clone();
                    }
                    Task::done(Message::SelectAlbum(album))
                } else {
                    Task::none()
                }
            }
            Message::TrackContextMenuGoToArtist(track) => {
                self.catalog.close_track_context_menu();
                if let Some(artist) = track
                    .artist
                    .clone()
                    .or_else(|| track.artists.first().cloned())
                {
                    Task::done(Message::SelectArtist(artist))
                } else {
                    Task::none()
                }
            }
            Message::AlbumMoreMenuPlayNow(album) => {
                self.catalog.close_track_context_menu();
                Task::done(Message::PlayAlbum(album))
            }
            Message::AlbumMoreMenuPlayNext(album) => {
                let tracks = self.resolve_album_menu_tracks(album.id);
                self.catalog.close_track_context_menu();
                self.apply_manual_queue_tracks(tracks, true)
            }
            Message::AlbumMoreMenuAddToQueue(album) => {
                let tracks = self.resolve_album_menu_tracks(album.id);
                self.catalog.close_track_context_menu();
                self.apply_manual_queue_tracks(tracks, false)
            }
            Message::AlbumMoreMenuToggleCollection(album_id) => {
                self.catalog.close_track_context_menu();
                Task::done(Message::ToggleFavoriteAlbum(album_id))
            }
            Message::AlbumMoreMenuGoToArtist(artist) => {
                self.catalog.close_track_context_menu();
                Task::done(Message::SelectArtist(artist))
            }
            Message::LoadUserPlaylists => {
                if self.catalog.is_loading_user_playlists {
                    return Task::none();
                }
                self.catalog.is_loading_user_playlists = true;
                let client = self.client.clone();
                Task::perform(
                    async move { client.get_user_playlists().await.map_err(|e| e.to_string()) },
                    Message::UserPlaylistsLoaded,
                )
            }
            Message::UserPlaylistsLoaded(result) => {
                self.catalog.is_loading_user_playlists = false;
                if let Ok(playlists) = result {
                    self.catalog.set_user_playlists(playlists);
                }
                Task::none()
            }
            Message::SetAddToPlaylistSubmenuOpen(is_open) => {
                self.catalog.set_add_to_playlist_submenu_open(is_open);
                if is_open {
                    self.ensure_user_playlists_task()
                } else {
                    Task::none()
                }
            }
            Message::ToggleAddToPlaylistSubmenu => {
                self.catalog.toggle_add_to_playlist_submenu();
                if self
                    .catalog
                    .track_context_menu
                    .as_ref()
                    .is_some_and(|m| m.is_add_to_playlist_open)
                {
                    self.ensure_user_playlists_task()
                } else {
                    Task::none()
                }
            }
            Message::OpenAllPlaylistsModal(target) => {
                self.catalog.open_all_playlists_modal(target);
                let focus_task = text_input::focus(text_input::Id::new(
                    views::playlists::ALL_PLAYLISTS_SEARCH_INPUT_ID,
                ));
                let load_task = self.ensure_user_playlists_task();
                Task::batch(vec![focus_task, load_task])
            }
            Message::CloseAllPlaylistsModal => {
                self.catalog.close_all_playlists_modal();
                Task::none()
            }
            Message::AllPlaylistsModalSearchChanged(query) => {
                self.catalog.add_to_playlist_search_query = query;
                Task::none()
            }
            Message::PromptCreatePlaylistWithTarget(target) => {
                self.catalog.prompt_create_playlist_with_target(target);
                Task::none()
            }
            Message::AddTracksToPlaylist {
                playlist_uuid,
                playlist_title,
                track_ids,
                allow_duplicates,
            } => {
                self.catalog.close_track_context_menu();
                self.catalog.close_all_playlists_modal();
                self.catalog.duplicate_track_prompt = None;
                if track_ids.is_empty() {
                    return Task::none();
                }

                let client = self.client.clone();
                let uuid = playlist_uuid.clone();
                let ids_req = track_ids.clone();
                Task::perform(
                    async move {
                        match client
                            .add_tracks_to_playlist(&uuid, &ids_req, allow_duplicates)
                            .await
                        {
                            Ok(()) => AddToPlaylistOutcome::Added,
                            Err(ApiError::DuplicatePlaylistTrack) => {
                                AddToPlaylistOutcome::Duplicate
                            }
                            Err(err) => AddToPlaylistOutcome::Error(err.to_string()),
                        }
                    },
                    move |outcome| Message::TracksAddedToPlaylist {
                        playlist_uuid: playlist_uuid.clone(),
                        playlist_title: playlist_title.clone(),
                        track_ids: track_ids.clone(),
                        outcome,
                    },
                )
            }
            Message::TracksAddedToPlaylist {
                playlist_uuid,
                playlist_title,
                track_ids,
                outcome,
            } => match outcome {
                AddToPlaylistOutcome::Added => {
                    let now_iso = current_utc_iso8601();
                    let count = track_ids.len() as u32;
                    self.catalog
                        .record_tracks_added_to_playlist(&playlist_uuid, count, &now_iso);
                    let feedback = if count == 1 {
                        format!("Added to {playlist_title}")
                    } else {
                        format!("Added {count} tracks to {playlist_title}")
                    };
                    let mut tasks = vec![self.show_playlist_feedback(feedback, false)];
                    if self
                        .catalog
                        .selected_playlist
                        .as_ref()
                        .is_some_and(|p| p.uuid == playlist_uuid)
                    {
                        let client = self.client.clone();
                        let uuid_req = playlist_uuid.clone();
                        tasks.push(Task::perform(
                            async move {
                                client
                                    .get_playlist_tracks(&uuid_req)
                                    .await
                                    .map_err(|e| e.to_string())
                            },
                            move |res| Message::PlaylistTracksLoaded {
                                playlist_uuid: playlist_uuid.clone(),
                                result: res,
                            },
                        ));
                    }
                    Task::batch(tasks)
                }
                AddToPlaylistOutcome::Duplicate => {
                    self.catalog.duplicate_track_prompt = Some(DuplicateTrackPrompt {
                        playlist_uuid,
                        playlist_title,
                        track_ids,
                    });
                    Task::none()
                }
                AddToPlaylistOutcome::Error(err) => {
                    let noun = if track_ids.len() == 1 {
                        "track"
                    } else {
                        "tracks"
                    };
                    self.show_playlist_feedback(format!("Failed to add {noun}: {err}"), true)
                }
            },
            Message::ConfirmAddDuplicateTrack => {
                if let Some(prompt) = self.catalog.duplicate_track_prompt.take() {
                    Task::done(Message::AddTracksToPlaylist {
                        playlist_uuid: prompt.playlist_uuid,
                        playlist_title: prompt.playlist_title,
                        track_ids: prompt.track_ids,
                        allow_duplicates: true,
                    })
                } else {
                    Task::none()
                }
            }
            Message::CloseDuplicateTrackModal => {
                self.catalog.duplicate_track_prompt = None;
                Task::none()
            }
            Message::ClearPlaylistActionFeedback(gen_id) => {
                self.catalog.clear_playlist_action_feedback(gen_id);
                Task::none()
            }

            // --- Global Keyboard Shortcuts & OS Media Controls ---
            Message::WindowHandleReady(hwnd) => {
                self.os_media = OsMediaController::new(hwnd, self.os_media_tx.clone());
                self.sync_os_media(true, true);
                self.sync_os_media_volume();
                Task::none()
            }
            Message::ShortcutTriggered(action) => {
                let is_authenticated = matches!(self.auth, AuthState::Authenticated { .. });
                let Some(action) =
                    resolve_shortcut_for_state(action, is_authenticated, self.has_blocking_modal())
                else {
                    return Task::none();
                };
                match action {
                    ShortcutAction::TogglePlayPause => Task::done(Message::TogglePlayPause),
                    ShortcutAction::ToggleMute => Task::done(Message::ToggleMute),
                    ShortcutAction::SeekBackward => self.seek_relative_secs(-5),
                    ShortcutAction::SeekForward => self.seek_relative_secs(5),
                    ShortcutAction::PreviousTrack => Task::done(Message::PreviousTrack),
                    ShortcutAction::NextTrack => Task::done(Message::NextTrack),
                    ShortcutAction::Stop => self.stop_playback(),
                    ShortcutAction::VolumeUp => Task::done(Message::SetVolume(
                        (self.playback.volume + 0.05).clamp(0.0, 1.0),
                    )),
                    ShortcutAction::VolumeDown => Task::done(Message::SetVolume(
                        (self.playback.volume - 0.05).clamp(0.0, 1.0),
                    )),
                    ShortcutAction::FocusSearch => self.focus_search_tab(),
                    ShortcutAction::NavigateBack => Task::done(Message::NavigateBack),
                    ShortcutAction::NavigateForward => Task::done(Message::NavigateForward),
                }
            }
            Message::OsMediaCommand(cmd) => match cmd {
                OsMediaCommand::Play => {
                    if matches!(
                        self.playback.status,
                        PlaybackStatus::Paused | PlaybackStatus::Stopped
                    ) {
                        Task::done(Message::TogglePlayPause)
                    } else {
                        Task::none()
                    }
                }
                OsMediaCommand::Pause => {
                    if self.playback.status == PlaybackStatus::Playing {
                        Task::done(Message::TogglePlayPause)
                    } else if self.playback.status == PlaybackStatus::Buffering {
                        let player = self.player.clone();
                        Task::perform(
                            async move {
                                let _ = player.pause().await;
                            },
                            |_| {
                                Message::AudioEventReceived(AudioEvent::StateChanged(
                                    PlaybackStatus::Paused,
                                ))
                            },
                        )
                    } else {
                        Task::none()
                    }
                }
                OsMediaCommand::Toggle => Task::done(Message::TogglePlayPause),
                OsMediaCommand::Next => Task::done(Message::NextTrack),
                OsMediaCommand::Previous => Task::done(Message::PreviousTrack),
                OsMediaCommand::Stop => self.stop_playback(),
                OsMediaCommand::SeekForward => self.seek_relative_secs(10),
                OsMediaCommand::SeekBackward => self.seek_relative_secs(-10),
                OsMediaCommand::SetPosition(pos) => {
                    let clamped = if let Some(track) = self.playback.current_track() {
                        pos.min(Duration::from_secs(track.duration))
                    } else {
                        pos
                    };
                    Task::done(Message::Seek(clamped))
                }
                OsMediaCommand::SetVolume(vol) => {
                    Task::done(Message::SetVolume((vol as f32).clamp(0.0, 1.0)))
                }
                OsMediaCommand::Raise => {
                    iced::window::get_latest().and_then(iced::window::gain_focus)
                }
            },
        }
    }

    fn start_track_stream(
        &mut self,
        track: Track,
        start_position: Option<Duration>,
        preserve_cover: bool,
    ) -> Task<Message> {
        if !preserve_cover {
            self.playback.cover_handle = None;
        }
        let generation = self.playback.allocate_generation();
        self.playback.active_generation = generation;
        self.playback.preload_window_open = false;
        self.playback.preload = None;
        self.playback.status = PlaybackStatus::Buffering;
        self.playback.current_position = start_position.unwrap_or(Duration::ZERO);
        self.playback.reset_position_throttle();
        self.catalog.clear_error();
        self.last_position_save = Some(std::time::Instant::now());
        self.sync_os_media(true, true);
        self.persist_settings(true);

        let client = self.client.clone();
        let http = client.http().clone();
        let track_id = track.id;
        let cover_url_opt = if self.playback.cover_handle.is_none() {
            track.cover_url(160)
        } else {
            None
        };

        let effective_tier = effective_track_tier(&track, self.playback.quality_tier);
        let effective_quality = effective_tier.to_api_quality();

        let stream_task = Task::perform(
            async move {
                client
                    .get_stream_url(track_id, effective_quality)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |result| Message::StreamUrlResolved {
                track: track.clone(),
                generation,
                start_position,
                result,
            },
        );

        let cover_task = if let Some(cover_url) = cover_url_opt {
            fetch_playback_cover_task(http, track_id, cover_url)
        } else {
            Task::none()
        };

        Task::batch(vec![stream_task, cover_task])
    }

    fn cancel_preload_in_engine(&mut self) {
        self.playback.preload = None;
        let player = self.player.clone();
        tokio::spawn(async move {
            let _ = player.cancel_preload().await;
        });
    }

    fn reconcile_preload_after_seek(&mut self, pos: Duration) -> Task<Message> {
        let Some(track) = self.playback.current_track() else {
            return Task::none();
        };
        let remaining = Duration::from_secs(track.duration).saturating_sub(pos);
        let window = Duration::from_secs(audio::AudioBufferQuality::READ_AHEAD_SECS);
        if remaining > window {
            self.playback.preload_window_open = false;
            return self.reconcile_preload();
        }
        Task::none()
    }

    /// Reconcile active gapless preload state against queue order, repeat/shuffle mode,
    /// quality tier, and user gapless setting.
    fn reconcile_preload(&mut self) -> Task<Message> {
        if !self.settings.gapless_playback
            || !self.playback.preload_window_open
            || self.playback.status == PlaybackStatus::Stopped
        {
            if self.playback.preload.is_some() {
                self.cancel_preload_in_engine();
            }
            return Task::none();
        }

        let is_repeat_once = self.playback.queue.repeat_mode() == crate::state::RepeatMode::Once;
        let current_cover_url = self.playback.current_track().and_then(|t| t.cover_url(160));
        let Some(next_track) = self.playback.queue.peek_next(true).cloned() else {
            if self.playback.preload.is_some() {
                self.cancel_preload_in_engine();
            }
            return Task::none();
        };

        let effective_tier = effective_track_tier(&next_track, self.playback.quality_tier);

        // Keep existing preload if target track, quality, and repeat mode still match
        if let Some(ref existing) = self.playback.preload {
            if existing.track.id == next_track.id
                && existing.quality == effective_tier
                && existing.is_repeat_once == is_repeat_once
            {
                return Task::none();
            }
        }

        // Target changed: allocate fresh preload generation and trigger preload
        let preload_gen = self.playback.allocate_generation();
        let next_cover_url = next_track.cover_url(160);
        let inherited_cover = if next_cover_url.is_some() && next_cover_url == current_cover_url {
            self.playback.cover_handle.clone()
        } else {
            None
        };

        self.playback.preload = Some(crate::state::playback::PreloadedTrackState {
            track: next_track.clone(),
            generation: preload_gen,
            quality: effective_tier,
            is_repeat_once,
            resolved_url: None,
            audio_ready: false,
            cover_handle: inherited_cover.clone(),
        });

        let cover_task = if inherited_cover.is_none() {
            next_cover_url
                .map(|url| {
                    fetch_preload_cover_task(
                        self.client.http().clone(),
                        next_track.id,
                        preload_gen,
                        url,
                    )
                })
                .unwrap_or_else(Task::none)
        } else {
            Task::none()
        };

        if is_repeat_once {
            let player = self.player.clone();
            let track_id = next_track.id;
            let buffer_quality = to_audio_buffer_quality(effective_tier);
            let duration_secs = Some(next_track.duration);
            tokio::spawn(async move {
                let _ = player
                    .preload_repeat_current(track_id, preload_gen, buffer_quality, duration_secs)
                    .await;
            });
            return cover_task;
        }

        let client = self.client.clone();
        let track_id = next_track.id;
        let api_quality = effective_tier.to_api_quality();
        let url_task = Task::perform(
            async move {
                client
                    .get_stream_url(track_id, api_quality)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |result| Message::PreloadUrlResolved {
                track: next_track.clone(),
                generation: preload_gen,
                quality: effective_tier,
                is_repeat_once,
                result,
            },
        );

        Task::batch([url_task, cover_task])
    }

    fn promote_preloaded_track(
        &mut self,
        next_track: Track,
        preloaded: crate::state::playback::PreloadedTrackState,
        prev_cover_url: Option<String>,
    ) -> Task<Message> {
        self.playback.active_generation = preloaded.generation;
        self.playback.preload_window_open = false;
        self.playback.current_position = Duration::ZERO;
        self.playback.reset_position_throttle();
        self.playback.status = PlaybackStatus::Playing;
        self.catalog.clear_error();
        self.last_position_save = Some(std::time::Instant::now());
        self.sync_os_media(true, true);
        self.persist_settings(true);
        self.persist_queue_async();

        let fallback_url = preloaded.resolved_url.unwrap_or_default();
        let buffer_quality = to_audio_buffer_quality(preloaded.quality);
        let duration_secs = Some(next_track.duration);
        let player = self.player.clone();
        let track_id = next_track.id;
        let expected_generation = preloaded.generation;
        tokio::spawn(async move {
            let _ = player
                .promote_preloaded(
                    track_id,
                    expected_generation,
                    fallback_url,
                    buffer_quality,
                    duration_secs,
                )
                .await;
        });

        let next_cover_url = next_track.cover_url(160);
        let cover_task = if let Some(preloaded_cover) = preloaded.cover_handle {
            self.playback.cover_handle = Some(preloaded_cover);
            Task::none()
        } else if next_cover_url != prev_cover_url {
            self.playback.cover_handle = None;
            next_cover_url
                .map(|url| {
                    fetch_playback_cover_task(self.client.http().clone(), next_track.id, url)
                })
                .unwrap_or_else(Task::none)
        } else {
            Task::none()
        };

        if self.catalog.is_queue_open {
            Task::batch([cover_task, self.sync_and_fetch_queue_covers()])
        } else {
            cover_task
        }
    }

    fn ensure_user_playlists_task(&mut self) -> Task<Message> {
        if !self.catalog.user_playlists_loaded && !self.catalog.is_loading_user_playlists {
            Task::done(Message::LoadUserPlaylists)
        } else {
            Task::none()
        }
    }

    fn apply_quality_tier(&mut self, tier: api::TidalQualityTier) -> Task<Message> {
        self.playback.quality_tier = tier;
        self.persist_settings(true);

        if self.playback.status != PlaybackStatus::Stopped {
            if let Some(track) = self.playback.current_track().cloned() {
                let track_id = track.id;
                let generation = self.playback.allocate_generation();
                self.playback.active_generation = generation;
                self.playback.preload_window_open = false;
                self.playback.preload = None;

                let client = self.client.clone();
                let player = self.player.clone();
                let current_pos = self.playback.current_position;
                let effective_tier = effective_track_tier(&track, tier);
                let api_quality = effective_tier.to_api_quality();
                let buffer_quality = to_audio_buffer_quality(effective_tier);
                let duration_secs = Some(track.duration);
                self.playback.status = PlaybackStatus::Buffering;

                return Task::perform(
                    async move {
                        let url = client
                            .get_stream_url(track_id, api_quality)
                            .await
                            .map_err(|e| e.to_string())?;
                        player
                            .play_stream(
                                track_id,
                                generation,
                                url,
                                Some(current_pos),
                                buffer_quality,
                                duration_secs,
                            )
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(())
                    },
                    Message::StreamSwapped,
                );
            }
        }
        Task::none()
    }

    fn show_playlist_feedback(&mut self, msg: impl Into<String>, is_error: bool) -> Task<Message> {
        let gen_id = self.catalog.set_playlist_action_feedback(msg, is_error);
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_secs(3)).await;
                gen_id
            },
            Message::ClearPlaylistActionFeedback,
        )
    }

    fn resolve_album_menu_tracks(&self, album_id: u64) -> Vec<Track> {
        self.catalog
            .track_context_menu
            .as_ref()
            .and_then(|menu| match &menu.target {
                ContextMenuTarget::Album { album, tracks } if album.id == album_id => {
                    Some(tracks.clone())
                }
                _ => None,
            })
            .filter(|tracks| !tracks.is_empty())
            .unwrap_or_else(|| self.catalog.album_tracks.clone())
    }

    fn apply_manual_queue_tracks(
        &mut self,
        tracks: Vec<Track>,
        insert_next: bool,
    ) -> Task<Message> {
        if tracks.is_empty() {
            return Task::none();
        }
        let count = tracks.len();
        let started_track = if insert_next {
            self.playback.queue.insert_next_many(tracks)
        } else {
            self.playback.queue.enqueue_manual_many(tracks)
        };
        if let Some(first) = started_track {
            self.play_resolved_track(first)
        } else {
            let feedback = if insert_next {
                if count == 1 {
                    "Playing next".to_string()
                } else {
                    format!("Playing next ({count} tracks)")
                }
            } else if count == 1 {
                "Added to queue".to_string()
            } else {
                format!("Added {count} tracks to queue")
            };
            self.persist_queue_async();
            let preload_task = self.reconcile_preload();
            let feedback_task = self.show_playlist_feedback(feedback, false);
            if self.catalog.is_queue_open {
                Task::batch([
                    self.sync_and_fetch_queue_covers(),
                    preload_task,
                    feedback_task,
                ])
            } else {
                Task::batch([preload_task, feedback_task])
            }
        }
    }

    fn has_blocking_modal(&self) -> bool {
        self.catalog.duplicate_track_prompt.is_some()
            || self.catalog.add_to_playlist_modal_target.is_some()
            || self.catalog.is_create_playlist_modal_open
            || self.catalog.is_create_folder_modal_open
    }

    fn seek_relative_secs(&mut self, delta_secs: i64) -> Task<Message> {
        let Some(track) = self.playback.current_track() else {
            return Task::none();
        };
        let max_pos = Duration::from_secs(track.duration);
        let current = self.playback.current_position;
        let target = if delta_secs < 0 {
            current.saturating_sub(Duration::from_secs(delta_secs.unsigned_abs()))
        } else {
            current
                .saturating_add(Duration::from_secs(delta_secs as u64))
                .min(max_pos)
        };
        Task::done(Message::Seek(target))
    }

    fn stop_playback(&mut self) -> Task<Message> {
        self.playback.status = PlaybackStatus::Stopped;
        self.playback.current_position = Duration::ZERO;
        self.playback.preload_window_open = false;
        self.playback.preload = None;
        self.sync_os_media(false, true);
        self.persist_settings(true);
        let player = self.player.clone();
        tokio::spawn(async move {
            let _ = player.stop().await;
        });
        Task::none()
    }

    fn focus_search_tab(&mut self) -> Task<Message> {
        let needs_navigation = self.catalog.current_tab != NavTab::Search
            || self.catalog.is_queue_open
            || self.catalog.selected_album.is_some()
            || self.catalog.selected_artist.is_some()
            || self.catalog.selected_playlist.is_some()
            || self.catalog.selected_folder.is_some();

        let cover_task = if needs_navigation {
            self.catalog.close_queue();
            self.catalog.close_track_context_menu();
            self.catalog.close_album_sort_menu();
            self.catalog.close_playlist_sort_menu();
            self.catalog.close_new_menu();
            self.catalog.close_create_modal();
            self.catalog.history.navigate_to(ViewRoute::Search);
            self.catalog.set_tab(NavTab::Search);
            self.catalog.close_album_detail();
            self.catalog.close_artist_detail();
            self.catalog.close_playlist_detail();
            self.catalog.close_folder_detail();
            self.sync_and_fetch_search_covers()
        } else {
            self.catalog.close_track_context_menu();
            self.catalog.close_new_menu();
            Task::none()
        };

        let focus_task =
            text_input::focus(text_input::Id::new(views::search::GLOBAL_SEARCH_INPUT_ID));
        Task::batch(vec![cover_task, focus_task])
    }

    fn sync_os_media(&mut self, force_metadata: bool, force_playback: bool) {
        let Some(ref mut media) = self.os_media else {
            return;
        };
        if let Some(track) = self.playback.current_track() {
            media.set_metadata(track, force_metadata);
            media.set_playback(
                self.playback.status,
                self.playback.current_position,
                force_playback,
            );
        } else {
            media.clear_metadata();
        }
    }

    fn sync_os_media_volume(&mut self) {
        if let Some(ref mut media) = self.os_media {
            let effective = if self.playback.is_muted {
                0.0
            } else {
                self.playback.volume
            };
            media.set_volume(effective);
        }
    }

    fn apply_route(&mut self, route: ViewRoute) -> Task<Message> {
        self.catalog.close_queue();
        self.catalog.close_track_context_menu();
        self.catalog.close_all_playlists_modal();
        self.catalog.duplicate_track_prompt = None;
        self.catalog.close_album_sort_menu();
        self.catalog.close_playlist_sort_menu();
        self.catalog.close_new_menu();
        self.catalog.close_create_modal();
        match route {
            ViewRoute::Collection(tab) => {
                self.catalog.set_tab(NavTab::Collection);
                self.catalog.collection_tab = tab;
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                if tab == CollectionTab::Albums {
                    if self.catalog.albums_sort
                        != (AlbumSortColumn::DateAdded, SortDirection::Descending)
                    {
                        self.catalog.albums_sort =
                            (AlbumSortColumn::DateAdded, SortDirection::Descending);
                        Task::done(Message::LoadAlbums)
                    } else if self.catalog.favorite_albums.is_empty()
                        && !self.catalog.is_loading_albums
                    {
                        Task::done(Message::LoadAlbums)
                    } else {
                        self.sync_and_fetch_album_covers()
                    }
                } else if tab == CollectionTab::Artists {
                    if self.catalog.favorite_artists.is_empty() && !self.catalog.is_loading_artists
                    {
                        Task::done(Message::LoadArtists)
                    } else {
                        self.sync_and_fetch_artist_covers()
                    }
                } else if tab == CollectionTab::Playlists {
                    if self.catalog.collection_playlists.is_empty()
                        && !self.catalog.is_loading_playlists
                    {
                        Task::done(Message::LoadPlaylists)
                    } else {
                        self.sync_and_fetch_playlist_covers()
                    }
                } else {
                    Task::none()
                }
            }
            ViewRoute::AlbumDetail(album) => {
                let album = *album;
                self.catalog.set_tab(NavTab::Collection);
                self.catalog.collection_tab = CollectionTab::Albums;
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                let album_id = album.id;
                self.catalog.select_album(album);
                let client = self.client.clone();
                let mut tasks = vec![Task::perform(
                    async move {
                        client
                            .get_album_tracks(album_id)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |result| Message::AlbumTracksLoaded { album_id, result },
                )];

                if !self.catalog.favorite_track_ids_loaded
                    && !self.catalog.is_syncing_favorite_track_ids
                {
                    tasks.push(Task::done(Message::SyncFavoriteTrackIds));
                }

                Task::batch(tasks)
            }
            ViewRoute::ArtistDetail(artist) => {
                let artist = *artist;
                self.catalog.set_tab(NavTab::Collection);
                self.catalog.collection_tab = CollectionTab::Artists;
                self.catalog.close_album_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                let artist_id = artist.id;
                self.catalog.select_artist(artist.clone());
                let client = self.client.clone();

                let mut tasks = Vec::new();
                if !self.catalog.artist_covers.contains_key(&artist_id)
                    && !self.catalog.in_flight_artist_covers.contains(&artist_id)
                    && !self.catalog.failed_artist_covers.contains(&artist_id)
                {
                    if let Some(pic_url) = artist.picture_url(320) {
                        self.catalog.in_flight_artist_covers.insert(artist_id);
                        tasks.push(self.fetch_single_artist_cover(artist_id, pic_url));
                    }
                }

                tasks.push(Task::perform(
                    async move {
                        let bio_fut = client.get_artist_bio(artist_id);
                        let tracks_fut = client.get_artist_top_tracks(artist_id, 20);
                        let albums_fut = client.get_artist_albums(artist_id, 100);
                        let (bio_res, tracks_res, albums_res) =
                            tokio::join!(bio_fut, tracks_fut, albums_fut);
                        (
                            bio_res.map_err(|e| e.to_string()),
                            tracks_res.map_err(|e| e.to_string()),
                            albums_res.map_err(|e| e.to_string()),
                        )
                    },
                    move |(bio, top_tracks, albums)| Message::ArtistProfileLoaded {
                        artist_id,
                        bio,
                        top_tracks,
                        albums,
                    },
                ));

                Task::batch(tasks)
            }
            ViewRoute::PlaylistDetail(playlist) => {
                let playlist = *playlist;
                self.catalog.set_tab(NavTab::Collection);
                self.catalog.collection_tab = CollectionTab::Playlists;
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_folder_detail();
                let playlist_uuid = playlist.uuid.clone();
                let playlist_uuid_fetch = playlist_uuid.clone();
                self.catalog.select_playlist(playlist.clone());
                let client = self.client.clone();

                let mut tasks = vec![Task::perform(
                    async move {
                        client
                            .get_playlist_tracks(&playlist_uuid_fetch)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |result| Message::PlaylistTracksLoaded {
                        playlist_uuid: playlist_uuid.clone(),
                        result,
                    },
                )];

                if !self.catalog.playlist_covers.contains_key(&playlist.uuid)
                    && !self
                        .catalog
                        .in_flight_playlist_covers
                        .contains(&playlist.uuid)
                    && !self.catalog.failed_playlist_covers.contains(&playlist.uuid)
                {
                    if let Some(cover_url) = playlist.cover_url(320) {
                        self.catalog
                            .in_flight_playlist_covers
                            .insert(playlist.uuid.clone());
                        tasks.push(
                            self.fetch_single_playlist_cover(playlist.uuid.clone(), cover_url),
                        );
                    }
                }

                Task::batch(tasks)
            }
            ViewRoute::FolderDetail(folder) => {
                let folder = *folder;
                self.catalog.set_tab(NavTab::Collection);
                self.catalog.collection_tab = CollectionTab::Playlists;
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                let folder_id = folder.id.clone();
                let folder_id_fetch = folder_id.clone();
                self.catalog.select_folder(folder);
                let client = self.client.clone();

                Task::perform(
                    async move {
                        client
                            .get_all_folder_items(&folder_id_fetch)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |result| Message::FolderItemsLoaded {
                        folder_id: folder_id.clone(),
                        result,
                    },
                )
            }
            ViewRoute::Search => {
                self.catalog.set_tab(NavTab::Search);
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                self.sync_and_fetch_search_covers()
            }
            ViewRoute::Settings(tab) => {
                self.catalog.set_tab(NavTab::Settings);
                self.catalog.settings_tab = tab;
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                Task::none()
            }
            ViewRoute::Queue => {
                self.catalog.is_queue_open = true;
                self.catalog.queue_drag = None;
                self.catalog.queue_drag_settle = None;
                self.catalog.queue_scroll_y = 0.0;
                self.catalog.queue_max_scroll_y = 0.0;
                self.catalog.close_album_detail();
                self.catalog.close_artist_detail();
                self.catalog.close_playlist_detail();
                self.catalog.close_folder_detail();
                self.sync_and_fetch_queue_covers()
            }
        }
    }

    fn play_resolved_track(&mut self, track: Track) -> Task<Message> {
        let track = if let Some(fav) = self
            .catalog
            .favorite_tracks
            .iter()
            .find(|ft| ft.id == track.id)
        {
            fav.clone()
        } else {
            track
        };
        self.persist_queue_async();
        let stream_task = self.start_track_stream(track, None, false);
        if self.catalog.is_queue_open {
            Task::batch([stream_task, self.sync_and_fetch_queue_covers()])
        } else {
            stream_task
        }
    }

    fn sync_and_fetch_queue_covers(&mut self) -> Task<Message> {
        let mut visible_tracks: Vec<&Track> = Vec::new();
        if let Some(curr) = self.playback.current_track() {
            visible_tracks.push(curr);
        }
        visible_tracks.extend(self.playback.queue.manual_upcoming().iter().take(15));
        let context_upcoming = self.playback.queue.context_upcoming();
        let viewport_h = if self.catalog.queue_viewport_height > 0.0 {
            self.catalog.queue_viewport_height
        } else {
            800.0
        };
        let first_visible =
            (self.catalog.queue_scroll_y / views::queue::QUEUE_CARD_STRIDE).floor() as usize;
        let visible_rows = ((viewport_h / views::queue::QUEUE_CARD_STRIDE).ceil() as usize).max(1);
        let start = first_visible.saturating_sub(3);
        let end = (first_visible + visible_rows + 5).min(context_upcoming.len());
        if start < end {
            visible_tracks.extend(context_upcoming[start..end].iter().copied());
        }

        let missing = self.catalog.sync_visible_queue_covers(&visible_tracks);
        if missing.is_empty() {
            return Task::none();
        }
        let tasks: Vec<Task<Message>> = missing
            .into_iter()
            .map(|(album_id, requested_size, cover_url)| {
                self.fetch_single_album_cover(album_id, requested_size, cover_url)
            })
            .collect();
        Task::batch(tasks)
    }

    fn fetch_single_album_cover(
        &self,
        album_id: u64,
        requested_size: u32,
        cover_url: String,
    ) -> Task<Message> {
        let needed_ids = Arc::clone(&self.catalog.shared_needed_album_ids);
        let sem = Arc::clone(&self.cover_semaphore);
        let http = self.client.http().clone();

        Task::perform(
            async move {
                if let Ok(lock) = needed_ids.read() {
                    if !lock.contains(&album_id) {
                        return CoverLoadOutcome::Cancelled;
                    }
                }

                let _permit = match sem.acquire().await {
                    Ok(p) => p,
                    Err(_) => return CoverLoadOutcome::Failed,
                };

                if let Ok(lock) = needed_ids.read() {
                    if !lock.contains(&album_id) {
                        return CoverLoadOutcome::Cancelled;
                    }
                }

                for attempt in 0..2 {
                    if attempt > 0 {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        if let Ok(lock) = needed_ids.read() {
                            if !lock.contains(&album_id) {
                                return CoverLoadOutcome::Cancelled;
                            }
                        }
                    }

                    match http.get(&cover_url).send().await {
                        Ok(res) if res.status().is_success() => {
                            if let Ok(bytes) = res.bytes().await {
                                let decoded = tokio::task::spawn_blocking(move || {
                                    image::load_from_memory(&bytes).ok().map(|img| {
                                        let rgba = img.to_rgba8();
                                        let (w, h) = rgba.dimensions();
                                        (w, h, rgba.into_raw())
                                    })
                                })
                                .await
                                .ok()
                                .flatten();

                                if let Some((w, h, raw)) = decoded {
                                    return CoverLoadOutcome::Loaded(w, h, raw);
                                }
                            }
                        }
                        _ => {}
                    }
                }

                CoverLoadOutcome::Failed
            },
            move |outcome| Message::AlbumCoverLoaded {
                album_id,
                requested_size,
                outcome,
            },
        )
    }

    fn fetch_single_playlist_cover(
        &self,
        playlist_uuid: String,
        cover_url: String,
    ) -> Task<Message> {
        let needed_uuids = Arc::clone(&self.catalog.shared_needed_playlist_uuids);
        let sem = Arc::clone(&self.cover_semaphore);
        let http = self.client.http().clone();
        let uuid_for_task = playlist_uuid.clone();

        Task::perform(
            async move {
                if let Ok(lock) = needed_uuids.read() {
                    if !lock.contains(&uuid_for_task) {
                        return CoverLoadOutcome::Cancelled;
                    }
                }

                let _permit = match sem.acquire().await {
                    Ok(p) => p,
                    Err(_) => return CoverLoadOutcome::Failed,
                };

                if let Ok(lock) = needed_uuids.read() {
                    if !lock.contains(&uuid_for_task) {
                        return CoverLoadOutcome::Cancelled;
                    }
                }

                for attempt in 0..2 {
                    if attempt > 0 {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        if let Ok(lock) = needed_uuids.read() {
                            if !lock.contains(&uuid_for_task) {
                                return CoverLoadOutcome::Cancelled;
                            }
                        }
                    }

                    match http.get(&cover_url).send().await {
                        Ok(res) if res.status().is_success() => {
                            if let Ok(bytes) = res.bytes().await {
                                let decoded = tokio::task::spawn_blocking(move || {
                                    image::load_from_memory(&bytes).ok().map(|img| {
                                        let rgba = img.to_rgba8();
                                        let (w, h) = rgba.dimensions();
                                        (w, h, rgba.into_raw())
                                    })
                                })
                                .await
                                .ok()
                                .flatten();

                                if let Some((w, h, raw)) = decoded {
                                    return CoverLoadOutcome::Loaded(w, h, raw);
                                }
                            }
                        }
                        _ => {}
                    }
                }

                CoverLoadOutcome::Failed
            },
            move |outcome| Message::PlaylistCoverLoaded {
                playlist_uuid: playlist_uuid.clone(),
                outcome,
            },
        )
    }

    fn fetch_single_artist_cover(&self, artist_id: u64, picture_url: String) -> Task<Message> {
        let needed_ids = Arc::clone(&self.catalog.shared_needed_artist_ids);
        let sem = Arc::clone(&self.cover_semaphore);
        let http = self.client.http().clone();

        Task::perform(
            async move {
                if let Ok(lock) = needed_ids.read() {
                    if !lock.contains(&artist_id) {
                        return CoverLoadOutcome::Cancelled;
                    }
                }

                let _permit = match sem.acquire().await {
                    Ok(p) => p,
                    Err(_) => return CoverLoadOutcome::Failed,
                };

                if let Ok(lock) = needed_ids.read() {
                    if !lock.contains(&artist_id) {
                        return CoverLoadOutcome::Cancelled;
                    }
                }

                for attempt in 0..2 {
                    if attempt > 0 {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        if let Ok(lock) = needed_ids.read() {
                            if !lock.contains(&artist_id) {
                                return CoverLoadOutcome::Cancelled;
                            }
                        }
                    }

                    match http.get(&picture_url).send().await {
                        Ok(res) if res.status().is_success() => {
                            if let Ok(bytes) = res.bytes().await {
                                let decoded = tokio::task::spawn_blocking(move || {
                                    image::load_from_memory(&bytes).ok().map(|img| {
                                        let rgba = img.to_rgba8();
                                        let (w, h) = rgba.dimensions();
                                        let mut raw = rgba.into_raw();
                                        apply_circular_mask(&mut raw, w, h);
                                        (w, h, raw)
                                    })
                                })
                                .await
                                .ok()
                                .flatten();

                                if let Some((w, h, raw)) = decoded {
                                    return CoverLoadOutcome::Loaded(w, h, raw);
                                }
                            }
                        }
                        _ => {}
                    }
                }

                CoverLoadOutcome::Failed
            },
            move |outcome| Message::ArtistCoverLoaded { artist_id, outcome },
        )
    }

    fn sync_and_fetch_album_covers(&mut self) -> Task<Message> {
        let missing = self.catalog.sync_visible_album_covers();
        if missing.is_empty() {
            return Task::none();
        }

        let tasks: Vec<Task<Message>> = missing
            .into_iter()
            .map(|(album_id, requested_size, cover_url)| {
                self.fetch_single_album_cover(album_id, requested_size, cover_url)
            })
            .collect();

        Task::batch(tasks)
    }

    fn sync_and_fetch_playlist_covers(&mut self) -> Task<Message> {
        let missing = self.catalog.sync_visible_playlist_covers();
        if missing.is_empty() {
            return Task::none();
        }

        let tasks: Vec<Task<Message>> = missing
            .into_iter()
            .map(|(uuid, cover_url)| self.fetch_single_playlist_cover(uuid, cover_url))
            .collect();

        Task::batch(tasks)
    }

    fn sync_and_fetch_artist_covers(&mut self) -> Task<Message> {
        let missing = self.catalog.sync_visible_artist_covers();
        if missing.is_empty() {
            return Task::none();
        }

        let tasks: Vec<Task<Message>> = missing
            .into_iter()
            .map(|(artist_id, picture_url)| self.fetch_single_artist_cover(artist_id, picture_url))
            .collect();

        Task::batch(tasks)
    }

    fn sync_and_fetch_artist_album_covers(&mut self) -> Task<Message> {
        if self.catalog.artist_albums.is_empty() {
            return Task::none();
        }
        self.catalog.update_shared_needed_album_ids();
        let target_size = crate::state::catalog::ALBUM_GRID_COVER_SIZE;
        let missing: Vec<(u64, String)> = self
            .catalog
            .artist_albums
            .iter()
            .filter_map(|album| {
                self.catalog
                    .needs_album_cover(album.id, target_size)
                    .then(|| album.cover_url(target_size).map(|url| (album.id, url)))
                    .flatten()
            })
            .collect();
        let mut tasks = Vec::with_capacity(missing.len());
        for (album_id, url) in missing {
            self.catalog
                .mark_album_cover_in_flight(album_id, target_size);
            tasks.push(self.fetch_single_album_cover(album_id, target_size, url));
        }
        Task::batch(tasks)
    }

    fn execute_search(&mut self, from_tab_switch: bool) -> Task<Message> {
        let query = self.catalog.search.query.trim().to_string();
        if query.is_empty() {
            self.catalog.clear_search();
            return Task::none();
        }

        let is_new_query = query != self.catalog.search.executed_query;
        if !is_new_query && !from_tab_switch && self.catalog.is_active_search_tab_loaded() {
            return Task::none();
        }

        let request_id = self.catalog.begin_search(query.clone());
        let tab = self.catalog.search.active_tab;
        let snap_task = iced::widget::scrollable::snap_to(
            iced::widget::scrollable::Id::new(views::search::SEARCH_SCROLLABLE_ID),
            iced::widget::scrollable::RelativeOffset::START,
        );
        let primary_fetch = self.dispatch_search_fetch(request_id, tab, query.clone(), 0, false);

        if is_new_query && tab != SearchTab::All {
            let overview_fetch =
                self.dispatch_search_fetch(request_id, SearchTab::All, query, 0, false);
            Task::batch(vec![snap_task, primary_fetch, overview_fetch])
        } else {
            Task::batch(vec![snap_task, primary_fetch])
        }
    }

    fn dispatch_search_fetch(
        &self,
        request_id: u64,
        tab: SearchTab,
        query: String,
        offset: u32,
        append: bool,
    ) -> Task<Message> {
        let client = self.client.clone();
        let limit = crate::state::catalog::SEARCH_PAGE_SIZE;

        Task::perform(
            async move {
                match tab {
                    SearchTab::All => client
                        .search_all(&query, 15)
                        .await
                        .map(SearchResultsPayload::All)
                        .map_err(|e| e.to_string()),
                    SearchTab::Tracks => client
                        .search_tracks_page(&query, limit, offset)
                        .await
                        .map(SearchResultsPayload::Tracks)
                        .map_err(|e| e.to_string()),
                    SearchTab::Albums => client
                        .search_albums_page(&query, limit, offset)
                        .await
                        .map(SearchResultsPayload::Albums)
                        .map_err(|e| e.to_string()),
                    SearchTab::Artists => client
                        .search_artists_page(&query, limit, offset)
                        .await
                        .map(SearchResultsPayload::Artists)
                        .map_err(|e| e.to_string()),
                    SearchTab::Playlists => client
                        .search_playlists_page(&query, limit, offset)
                        .await
                        .map(SearchResultsPayload::Playlists)
                        .map_err(|e| e.to_string()),
                }
            },
            move |result| Message::SearchResultsLoaded {
                request_id,
                append,
                result,
            },
        )
    }

    fn sync_and_fetch_search_covers(&mut self) -> Task<Message> {
        let (missing_albums, missing_artists, missing_playlists) =
            self.catalog.sync_visible_search_covers();

        let mut tasks = Vec::new();
        for (id, requested_size, url) in missing_albums {
            tasks.push(self.fetch_single_album_cover(id, requested_size, url));
        }
        for (id, url) in missing_artists {
            tasks.push(self.fetch_single_artist_cover(id, url));
        }
        for (uuid, url) in missing_playlists {
            tasks.push(self.fetch_single_playlist_cover(uuid, url));
        }

        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let auth_sub = match &self.auth {
            AuthState::Authorizing {
                auth_data,
                is_polling,
                ..
            } if *is_polling => {
                let interval = Duration::from_secs(auth_data.interval.max(3));
                iced::time::every(interval).map(|_| Message::PollTick)
            }
            _ => Subscription::none(),
        };

        let event_rx = self.audio_event_rx.clone();
        let audio_sub = Subscription::run_with_id(
            "audio-events",
            iced::stream::channel(64, |mut output| async move {
                let mut guard = event_rx.lock().await;
                while let Some(event) = guard.recv().await {
                    let _ = output.send(Message::AudioEventReceived(event)).await;
                }
            }),
        );

        let os_media_rx = Arc::clone(&self.os_media_rx);
        let os_media_sub = Subscription::run_with_id(
            "os-media-commands",
            iced::stream::channel(32, |mut output| async move {
                let mut guard = os_media_rx.lock().await;
                while let Some(cmd) = guard.recv().await {
                    let _ = output.send(Message::OsMediaCommand(cmd)).await;
                }
            }),
        );

        let window_sub = iced::event::listen_with(|event, _status, _id| match event {
            iced::Event::Window(iced::window::Event::Resized(size)) => {
                Some(Message::WindowResized(size.width, size.height))
            }
            iced::Event::Window(iced::window::Event::Moved(point)) => Some(Message::WindowMoved(
                point.x.round() as i32,
                point.y.round() as i32,
            )),
            iced::Event::Window(iced::window::Event::CloseRequested) => {
                Some(Message::WindowCloseRequested)
            }
            _ => None,
        });

        let shortcut_sub = iced::event::listen_with(|event, status, _id| {
            map_keyboard_event_raw(&event, status).map(Message::ShortcutTriggered)
        });

        let queue_drag_sub = if self.catalog.queue_drag.is_some() {
            iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::QueueDragMoved(position.y))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::QueueDragEnd),
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::QueueDragCancel),
                _ => None,
            })
        } else {
            Subscription::none()
        };

        Subscription::batch(vec![
            auth_sub,
            audio_sub,
            os_media_sub,
            window_sub,
            shortcut_sub,
            queue_drag_sub,
        ])
    }

    pub fn view(&self) -> Element<'_, Message> {
        let content: Element<'_, Message> = match &self.auth {
            AuthState::CheckingSavedSession => views::view_checking_session(),
            AuthState::LoggedOut { error } => views::view_logged_out(error.as_deref()),
            AuthState::Authorizing { .. } => views::view_authorizing(&self.auth),
            AuthState::Authenticated { .. } => {
                let current_track_id = self.playback.current_track().map(|t| t.id);
                let content_area: Element<'_, Message> = if self.catalog.is_queue_open {
                    views::view_queue(&self.catalog, &self.playback)
                } else if let Some(ref album) = self.catalog.selected_album {
                    views::view_album_detail(&self.catalog, album, current_track_id)
                } else if let Some(ref artist) = self.catalog.selected_artist {
                    views::view_artist_detail(&self.catalog, artist, current_track_id)
                } else if let Some(ref playlist) = self.catalog.selected_playlist {
                    views::playlists::view_playlist_detail(
                        &self.catalog,
                        playlist,
                        current_track_id,
                    )
                } else if let Some(ref folder) = self.catalog.selected_folder {
                    views::playlists::view_folder_detail(&self.catalog, folder)
                } else {
                    match self.catalog.current_tab {
                        NavTab::Collection | NavTab::SaveForLater => {
                            views::view_collection(&self.catalog, current_track_id)
                        }
                        NavTab::Search => views::view_search(&self.catalog, current_track_id),
                        NavTab::Settings => views::view_settings(
                            self.catalog.settings_tab,
                            &self.settings,
                            &self.playback,
                            &self.auth,
                        ),
                    }
                };

                let viewport = column![views::view_top_bar(&self.catalog.history), content_area,]
                    .width(Length::Fill)
                    .height(Length::Fill);

                let main_area = row![
                    views::view_sidebar(&self.auth, self.catalog.current_tab),
                    viewport,
                ]
                .height(Length::Fill);

                let main_area: Element<'_, Message> = if let Some((ref feedback_text, is_error)) =
                    self.catalog.playlist_action_feedback
                {
                    let border_color = if is_error {
                        theme::COLOR_DANGER
                    } else {
                        theme::COLOR_ACCENT_TEAL
                    };
                    let text_color = if is_error {
                        theme::COLOR_DANGER
                    } else {
                        theme::COLOR_TEXT_PRIMARY
                    };
                    let toast_pill = container(
                        text(feedback_text)
                            .size(11)
                            .font(theme::FONT_MONO)
                            .shaping(theme::text_shaping(feedback_text))
                            .color(text_color),
                    )
                    .padding(Padding {
                        top: 8.0,
                        right: 12.0,
                        bottom: 8.0,
                        left: 12.0,
                    })
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(theme::COLOR_SURFACE_PANEL)),
                        border: iced::Border {
                            color: border_color,
                            width: 1.0,
                            radius: 0.0.into(),
                        },
                        shadow: iced::Shadow {
                            color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.75),
                            offset: iced::Vector::new(0.0, 4.0),
                            blur_radius: 10.0,
                        },
                        ..Default::default()
                    });

                    let toast_layer = container(toast_pill)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .align_x(Alignment::End)
                        .align_y(Alignment::End)
                        .padding(Padding {
                            top: 0.0,
                            right: 20.0,
                            bottom: 16.0,
                            left: 0.0,
                        });

                    stack![main_area, toast_layer].into()
                } else {
                    main_area.into()
                };

                let is_current_liked = self
                    .playback
                    .current_track()
                    .is_some_and(|t| self.catalog.is_track_favorite(t.id));
                let is_menu_open = self.catalog.is_playback_track_menu_open();

                let app_layout = column![
                    main_area,
                    views::view_playback_bar(
                        &self.playback,
                        is_current_liked,
                        is_menu_open,
                        self.catalog.is_queue_open,
                        self.catalog.window_width,
                    ),
                ]
                .width(Length::Fill)
                .height(Length::Fill);

                let app_layout: Element<'_, Message> =
                    if let Some(ref menu_state) = self.catalog.track_context_menu {
                        let placement = if menu_state.anchor_above {
                            views::OverlayPlacement::AbovePoint(menu_state.position)
                        } else {
                            views::OverlayPlacement::AtPoint(menu_state.position)
                        };
                        let submenu = if menu_state.is_add_to_playlist_open {
                            Some(views::view_add_to_playlist_submenu(
                                &self.catalog,
                                menu_state.playlist_add_target(),
                            ))
                        } else {
                            None
                        };
                        let submenu_y_offset =
                            views::context_menu::add_to_playlist_y_offset(&menu_state.target);
                        views::overlay_context_menu(
                            app_layout,
                            views::view_track_context_menu(&self.catalog, menu_state),
                            submenu,
                            placement,
                            submenu_y_offset,
                            Message::CloseTrackContextMenu,
                        )
                    } else {
                        app_layout.into()
                    };

                if self.catalog.duplicate_track_prompt.is_some() {
                    views::overlay_modal(
                        app_layout,
                        views::playlists::view_duplicate_track_modal(),
                        Message::CloseDuplicateTrackModal,
                    )
                } else if let Some(ref target) = self.catalog.add_to_playlist_modal_target {
                    views::overlay_modal(
                        app_layout,
                        views::playlists::view_all_playlists_modal(&self.catalog, target),
                        Message::CloseAllPlaylistsModal,
                    )
                } else if self.catalog.is_create_playlist_modal_open {
                    views::overlay_modal(
                        app_layout,
                        views::playlists::view_create_playlist_modal(&self.catalog),
                        Message::CloseCreateModal,
                    )
                } else if self.catalog.is_create_folder_modal_open {
                    views::overlay_modal(
                        app_layout,
                        views::playlists::view_create_folder_modal(&self.catalog),
                        Message::CloseCreateModal,
                    )
                } else {
                    app_layout
                }
            }
        };

        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::app_background)
            .into()
    }
}

fn effective_track_tier(track: &Track, preferred: api::TidalQualityTier) -> api::TidalQualityTier {
    let available = track.available_quality_tiers();
    if available.contains(&preferred) {
        preferred
    } else {
        track.max_quality_tier()
    }
}

fn to_audio_buffer_quality(tier: api::TidalQualityTier) -> audio::AudioBufferQuality {
    match tier {
        api::TidalQualityTier::Low => audio::AudioBufferQuality::Low,
        api::TidalQualityTier::High => audio::AudioBufferQuality::Lossless,
        api::TidalQualityTier::Max => audio::AudioBufferQuality::HiRes,
    }
}

async fn fetch_playback_cover_rgba(
    http: reqwest::Client,
    cover_url: String,
) -> Option<(u32, u32, Vec<u8>)> {
    let res = http.get(&cover_url).send().await.ok()?;
    let bytes = res.bytes().await.ok()?;
    tokio::task::spawn_blocking(move || {
        image::load_from_memory(&bytes).ok().map(|img| {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            (w, h, rgba.into_raw())
        })
    })
    .await
    .ok()
    .flatten()
}

fn fetch_playback_cover_task(
    http: reqwest::Client,
    track_id: u64,
    cover_url: String,
) -> Task<Message> {
    Task::perform(fetch_playback_cover_rgba(http, cover_url), move |decoded| {
        Message::CoverImageLoaded { track_id, decoded }
    })
}

fn fetch_preload_cover_task(
    http: reqwest::Client,
    track_id: u64,
    generation: u64,
    cover_url: String,
) -> Task<Message> {
    Task::perform(fetch_playback_cover_rgba(http, cover_url), move |decoded| {
        Message::PreloadCoverLoaded {
            track_id,
            generation,
            decoded,
        }
    })
}

/// Formats the current UTC system time as ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`)
/// for optimistic local recency updates without extra datetime dependencies.
fn current_utc_iso8601() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Helper to apply an anti-aliased circular alpha mask directly to raw RGBA pixels.
fn apply_circular_mask(rgba: &mut [u8], width: u32, height: u32) {
    let radius = (width.min(height) as f32) / 2.0;
    let center_x = (width as f32) / 2.0;
    let center_y = (height as f32) / 2.0;
    let r_sq = radius * radius;
    let inner_r = (radius - 1.0).max(0.0);
    let inner_r_sq = inner_r * inner_r;

    for y in 0..height {
        let dy = (y as f32 + 0.5) - center_y;
        let dy_sq = dy * dy;
        for x in 0..width {
            let dx = (x as f32 + 0.5) - center_x;
            let dist_sq = dx * dx + dy_sq;
            let idx = ((y * width + x) * 4 + 3) as usize;
            if dist_sq >= r_sq {
                rgba[idx] = 0;
            } else if dist_sq > inner_r_sq {
                let dist = dist_sq.sqrt();
                let alpha_factor = (radius - dist).clamp(0.0, 1.0);
                rgba[idx] = ((rgba[idx] as f32) * alpha_factor) as u8;
            }
        }
    }
}

async fn fetch_and_decode_cover(
    http: reqwest::Client,
    sem: Arc<tokio::sync::Semaphore>,
    url: String,
    circular: bool,
) -> CoverLoadOutcome {
    let Ok(_permit) = sem.acquire().await else {
        return CoverLoadOutcome::Failed;
    };

    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        if let Ok(res) = http.get(&url).send().await {
            if res.status().is_success() {
                if let Ok(bytes) = res.bytes().await {
                    let decoded = tokio::task::spawn_blocking(move || {
                        image::load_from_memory(&bytes).ok().map(|img| {
                            let rgba = img.to_rgba8();
                            let (w, h) = rgba.dimensions();
                            let mut raw = rgba.into_raw();
                            if circular {
                                apply_circular_mask(&mut raw, w, h);
                            }
                            (w, h, raw)
                        })
                    })
                    .await
                    .ok()
                    .flatten();

                    if let Some((w, h, raw)) = decoded {
                        return CoverLoadOutcome::Loaded(w, h, raw);
                    }
                }
            }
        }
    }

    CoverLoadOutcome::Failed
}

fn map_keyboard_event_raw(
    event: &iced::Event,
    status: iced::event::Status,
) -> Option<ShortcutAction> {
    use iced::keyboard::{key::Named, Event as KeyEvent, Key};

    let iced::Event::Keyboard(KeyEvent::KeyPressed { key, modifiers, .. }) = event else {
        return None;
    };

    match key {
        Key::Named(Named::MediaPlayPause | Named::MediaPlay | Named::MediaPause) => {
            return Some(ShortcutAction::TogglePlayPause);
        }
        Key::Named(Named::MediaStop) => return Some(ShortcutAction::Stop),
        Key::Named(Named::MediaTrackNext) => return Some(ShortcutAction::NextTrack),
        Key::Named(Named::MediaTrackPrevious) => return Some(ShortcutAction::PreviousTrack),
        _ => {}
    }

    if modifiers.command() && !modifiers.alt() && !modifiers.shift() {
        match key {
            Key::Character(c) if c.eq_ignore_ascii_case("f") => {
                return Some(ShortcutAction::FocusSearch);
            }
            Key::Named(Named::ArrowUp) => return Some(ShortcutAction::VolumeUp),
            Key::Named(Named::ArrowDown) => return Some(ShortcutAction::VolumeDown),
            Key::Named(Named::ArrowLeft) if status == iced::event::Status::Ignored => {
                return Some(ShortcutAction::PreviousTrack);
            }
            Key::Named(Named::ArrowRight) if status == iced::event::Status::Ignored => {
                return Some(ShortcutAction::NextTrack);
            }
            _ => {}
        }
    }

    if modifiers.alt() && !modifiers.command() && !modifiers.shift() {
        match key {
            Key::Named(Named::ArrowLeft) => return Some(ShortcutAction::NavigateBack),
            Key::Named(Named::ArrowRight) => return Some(ShortcutAction::NavigateForward),
            _ => {}
        }
    }

    if status == iced::event::Status::Ignored
        && !modifiers.command()
        && !modifiers.control()
        && !modifiers.alt()
        && !modifiers.shift()
    {
        match key {
            Key::Named(Named::Space) => return Some(ShortcutAction::TogglePlayPause),
            Key::Character(c) if c.eq_ignore_ascii_case("m") => {
                return Some(ShortcutAction::ToggleMute);
            }
            Key::Named(Named::ArrowLeft) => return Some(ShortcutAction::SeekBackward),
            Key::Named(Named::ArrowRight) => return Some(ShortcutAction::SeekForward),
            _ => {}
        }
    }

    None
}

fn resolve_shortcut_for_state(
    action: ShortcutAction,
    is_authenticated: bool,
    has_blocking_modal: bool,
) -> Option<ShortcutAction> {
    if !is_authenticated {
        return None;
    }
    let is_media_or_stop = matches!(action, ShortcutAction::Stop);
    if has_blocking_modal && !is_media_or_stop {
        return None;
    }
    Some(action)
}

#[cfg(test)]
mod shortcut_tests {
    use super::{map_keyboard_event_raw, resolve_shortcut_for_state, ShortcutAction};
    use iced::event::Status;
    use iced::keyboard::{key::Named, key::Physical, Event as KeyEvent, Key, Location, Modifiers};

    fn key_press(key: Key, modifiers: Modifiers) -> iced::Event {
        iced::Event::Keyboard(KeyEvent::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Unidentified(iced::keyboard::key::NativeCode::Unidentified),
            location: Location::Standard,
            modifiers,
            text: None,
        })
    }

    #[test]
    fn unmodified_shortcuts_require_ignored_status() {
        let space = key_press(Key::Named(Named::Space), Modifiers::empty());
        assert_eq!(
            map_keyboard_event_raw(&space, Status::Ignored),
            Some(ShortcutAction::TogglePlayPause)
        );
        assert_eq!(map_keyboard_event_raw(&space, Status::Captured), None);

        let mute = key_press(Key::Character("m".into()), Modifiers::empty());
        assert_eq!(
            map_keyboard_event_raw(&mute, Status::Ignored),
            Some(ShortcutAction::ToggleMute)
        );
        assert_eq!(map_keyboard_event_raw(&mute, Status::Captured), None);

        let left = key_press(Key::Named(Named::ArrowLeft), Modifiers::empty());
        let right = key_press(Key::Named(Named::ArrowRight), Modifiers::empty());
        assert_eq!(
            map_keyboard_event_raw(&left, Status::Ignored),
            Some(ShortcutAction::SeekBackward)
        );
        assert_eq!(
            map_keyboard_event_raw(&right, Status::Ignored),
            Some(ShortcutAction::SeekForward)
        );
        assert_eq!(map_keyboard_event_raw(&left, Status::Captured), None);
        assert_eq!(map_keyboard_event_raw(&right, Status::Captured), None);
    }

    #[test]
    fn ctrl_arrow_lr_respects_text_input_capture_while_ctrl_f_and_volume_work() {
        let ctrl = Modifiers::COMMAND;
        let ctrl_left = key_press(Key::Named(Named::ArrowLeft), ctrl);
        let ctrl_right = key_press(Key::Named(Named::ArrowRight), ctrl);
        assert_eq!(
            map_keyboard_event_raw(&ctrl_left, Status::Ignored),
            Some(ShortcutAction::PreviousTrack)
        );
        assert_eq!(
            map_keyboard_event_raw(&ctrl_right, Status::Ignored),
            Some(ShortcutAction::NextTrack)
        );
        assert_eq!(map_keyboard_event_raw(&ctrl_left, Status::Captured), None);
        assert_eq!(map_keyboard_event_raw(&ctrl_right, Status::Captured), None);

        let ctrl_f = key_press(Key::Character("f".into()), ctrl);
        assert_eq!(
            map_keyboard_event_raw(&ctrl_f, Status::Captured),
            Some(ShortcutAction::FocusSearch)
        );

        let ctrl_up = key_press(Key::Named(Named::ArrowUp), ctrl);
        let ctrl_down = key_press(Key::Named(Named::ArrowDown), ctrl);
        assert_eq!(
            map_keyboard_event_raw(&ctrl_up, Status::Captured),
            Some(ShortcutAction::VolumeUp)
        );
        assert_eq!(
            map_keyboard_event_raw(&ctrl_down, Status::Captured),
            Some(ShortcutAction::VolumeDown)
        );

        let alt_left = key_press(Key::Named(Named::ArrowLeft), Modifiers::ALT);
        let alt_right = key_press(Key::Named(Named::ArrowRight), Modifiers::ALT);
        assert_eq!(
            map_keyboard_event_raw(&alt_left, Status::Captured),
            Some(ShortcutAction::NavigateBack)
        );
        assert_eq!(
            map_keyboard_event_raw(&alt_right, Status::Captured),
            Some(ShortcutAction::NavigateForward)
        );
    }

    #[test]
    fn hardware_media_keys_always_map() {
        let play_pause = key_press(Key::Named(Named::MediaPlayPause), Modifiers::empty());
        let next = key_press(Key::Named(Named::MediaTrackNext), Modifiers::empty());
        let prev = key_press(Key::Named(Named::MediaTrackPrevious), Modifiers::empty());
        let stop = key_press(Key::Named(Named::MediaStop), Modifiers::empty());

        assert_eq!(
            map_keyboard_event_raw(&play_pause, Status::Captured),
            Some(ShortcutAction::TogglePlayPause)
        );
        assert_eq!(
            map_keyboard_event_raw(&next, Status::Captured),
            Some(ShortcutAction::NextTrack)
        );
        assert_eq!(
            map_keyboard_event_raw(&prev, Status::Captured),
            Some(ShortcutAction::PreviousTrack)
        );
        assert_eq!(
            map_keyboard_event_raw(&stop, Status::Captured),
            Some(ShortcutAction::Stop)
        );
    }

    #[test]
    fn state_guard_blocks_unauthenticated_and_modal_shortcuts() {
        assert_eq!(
            resolve_shortcut_for_state(ShortcutAction::TogglePlayPause, false, false),
            None
        );
        assert_eq!(
            resolve_shortcut_for_state(ShortcutAction::FocusSearch, true, true),
            None
        );
        assert_eq!(
            resolve_shortcut_for_state(ShortcutAction::FocusSearch, true, false),
            Some(ShortcutAction::FocusSearch)
        );
    }
}
