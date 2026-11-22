use reqwest::{Client, StatusCode};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::{info, warn};

use crate::auth::device::{
    poll_device_token, refresh_access_token, request_device_authorization, AuthConfig,
};
use crate::auth::session::AuthSession;
use crate::error::ApiError;
use crate::models::auth::{DeviceAuthPollStatus, DeviceAuthResponse, TokenResponse};
use crate::models::compact::{CompactAlbum, CompactArtist, CompactTrack};
use crate::models::playlist::{FolderCollectionResponse, Playlist, PlaylistItem};
use crate::models::track::{
    sanitize_bio_markup, Album, AlbumTracksResponse, Artist, ArtistAlbumsResponse, ArtistBio,
    ArtistTracksResponse, AudioQuality, FavoriteAlbumsResponse, FavoriteArtistsResponse,
    FavoriteTracksResponse, GlobalSearchResult, MediaMetadata, PaginatedPage, PlaybackInfo,
    PlaybackStream, SearchResult, Track,
};

type CompactArtistTuple = (Option<u64>, Arc<str>, Arc<str>, Vec<(u64, Arc<str>)>);

fn intern_compact_artists(
    primary: Option<(u64, String)>,
    list: Vec<(u64, String)>,
    pool: &mut HashMap<String, Arc<str>>,
) -> CompactArtistTuple {
    let mut intern = |name: String| -> Arc<str> {
        pool.entry(name)
            .or_insert_with_key(|k| Arc::from(k.as_str()))
            .clone()
    };

    let primary_pair = primary.or_else(|| list.first().cloned());
    let artist_id = primary_pair.as_ref().map(|(id, _)| *id);
    let artist_name = primary_pair
        .map(|(_, name)| intern(name))
        .unwrap_or_else(|| Arc::from("Unknown Artist"));

    if list.len() > 1 {
        let mut artists = Vec::with_capacity(list.len());
        let mut joined = String::new();
        for (idx, (id, name)) in list.into_iter().enumerate() {
            if idx > 0 {
                joined.push_str(", ");
            }
            joined.push_str(&name);
            artists.push((id, intern(name)));
        }
        let artists_display = intern(joined);
        (artist_id, artist_name, artists_display, artists)
    } else {
        (artist_id, artist_name.clone(), artist_name, Vec::new())
    }
}

/// Primary client for interacting with the Tidal API and authentication services.
#[derive(Debug, Clone)]
pub struct TidalClient {
    http: Client,
    config: AuthConfig,
    session: Arc<RwLock<Option<AuthSession>>>,
    session_file_path: Arc<RwLock<Option<PathBuf>>>,
}

impl TidalClient {
    /// Create a new Tidal client with custom configuration.
    pub fn new(config: AuthConfig) -> Self {
        let http = Client::builder()
            .user_agent("Neap/0.1.0")
            .pool_max_idle_per_host(2)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(25))
            .build()
            .expect("Failed to build reqwest HTTP client with rustls");

        Self {
            http,
            config,
            session: Arc::new(RwLock::new(None)),
            session_file_path: Arc::new(RwLock::new(None)),
        }
    }

    /// Create a Tidal client configured with standard client credentials.
    pub fn with_default_config() -> Self {
        Self::new(AuthConfig::default())
    }

    /// Access the client configuration.
    pub fn config(&self) -> &AuthConfig {
        &self.config
    }

    /// Access the underlying reqwest client.
    pub fn http(&self) -> &Client {
        &self.http
    }

    /// Check if the client currently holds an active, non-expired session.
    pub async fn is_authenticated(&self) -> bool {
        let guard = self.session.read().await;
        if let Some(ref session) = *guard {
            !session.is_expired()
        } else {
            false
        }
    }

    /// Retrieve a snapshot of the current session, if available.
    pub async fn session(&self) -> Option<AuthSession> {
        self.session.read().await.clone()
    }

    /// Explicitly store an authentication session.
    pub async fn set_session(&self, session: AuthSession) {
        let mut guard = self.session.write().await;
        *guard = Some(session);
    }

    /// Clear the current authentication session (logout).
    pub async fn clear_session(&self) {
        let mut guard = self.session.write().await;
        *guard = None;
    }

    /// Initiate the OAuth 2.0 Device Authorization Flow.
    pub async fn request_device_code(&self) -> Result<DeviceAuthResponse, ApiError> {
        request_device_authorization(&self.http, &self.config).await
    }

    /// Poll Tidal's token endpoint using the device code.
    pub async fn poll_device_token(
        &self,
        device_code: &str,
    ) -> Result<DeviceAuthPollStatus, ApiError> {
        let status = poll_device_token(&self.http, &self.config, device_code).await?;

        if let DeviceAuthPollStatus::Success(ref token_response) = status {
            let session = AuthSession::from_token_response(
                token_response.clone(),
                Some(self.config.client_id.clone()),
            );
            info!("Device authorization successful; updating active session");
            self.set_session(session).await;
        }

        Ok(status)
    }

    /// Refresh the session using the stored refresh token.
    ///
    /// Preserves existing `refresh_token`, `user`, and `client_id` when the
    /// authorization server does not issue a new refresh token (RFC 6749 Section 6).
    pub async fn refresh_session(&self) -> Result<TokenResponse, ApiError> {
        let (refresh_token, prev_session) = {
            let guard = self.session.read().await;
            let session = guard.as_ref().ok_or(ApiError::Unauthorized)?;
            let refresh_token = session
                .refresh_token
                .clone()
                .ok_or(ApiError::MissingRefreshToken)?;
            (refresh_token, session.clone())
        };

        let token_resp = refresh_access_token(&self.http, &self.config, &refresh_token).await?;
        let new_session = AuthSession::from_refresh(token_resp.clone(), &prev_session);
        self.set_session(new_session).await;
        info!("Access token successfully refreshed");

        // Automatically persist the refreshed session if a file path is known
        let _ = self.save_default_session().await;

        Ok(token_resp)
    }

    /// Persist the active session to a JSON file.
    pub async fn save_session_to_file<P: AsRef<Path>>(&self, path: P) -> Result<(), ApiError> {
        let path = path.as_ref();
        let session_opt = {
            let guard = self.session.read().await;
            guard.clone()
        };

        if let Some(session) = session_opt {
            session.save_to_file_async(path).await?;
            let mut path_guard = self.session_file_path.write().await;
            *path_guard = Some(path.to_path_buf());
            Ok(())
        } else {
            Err(ApiError::Unauthorized)
        }
    }

    /// Load a previously persisted session from disk and set it as active.
    pub async fn load_session_from_file<P: AsRef<Path>>(
        &self,
        path: P,
    ) -> Result<AuthSession, ApiError> {
        let path = path.as_ref();
        let session = AuthSession::load_from_file_async(path).await?;
        // Validate that session was created with matching client_id
        if session.client_id.as_deref() != Some(&self.config.client_id) {
            return Err(ApiError::Unauthorized);
        }

        let mut path_guard = self.session_file_path.write().await;
        *path_guard = Some(path.to_path_buf());

        self.set_session(session.clone()).await;
        Ok(session)
    }

    /// Persist the active session to the default or active system configuration location.
    pub async fn save_default_session(&self) -> Result<(), ApiError> {
        let active_path = {
            let guard = self.session_file_path.read().await;
            guard.clone()
        };
        let target_path = match active_path {
            Some(p) => p,
            None => AuthSession::default_file_path()?,
        };
        self.save_session_to_file(target_path).await
    }

    /// Load the active session from the default system configuration location.
    pub async fn load_default_session(&self) -> Result<AuthSession, ApiError> {
        let path = AuthSession::default_file_path()?;
        self.load_session_from_file(path).await
    }

    /// Remove the default session file (logout cleanup).
    pub async fn delete_default_session(&self) -> Result<(), ApiError> {
        let active_path = {
            let guard = self.session_file_path.read().await;
            guard.clone()
        };
        if let Some(p) = active_path {
            let _ = tokio::fs::remove_file(p).await;
        }
        AuthSession::delete_default_file_async().await
    }

    /// Helper to get authorization header, optional country code, and user ID.
    async fn auth_context(&self) -> Result<(String, Option<String>, Option<u64>), ApiError> {
        let guard = self.session.read().await;
        if let Some(ref session) = *guard {
            let header = session.bearer_header();
            let country = session.user.as_ref().and_then(|u| u.country_code.clone());
            let user_id = session.user.as_ref().map(|u| u.user_id);
            Ok((header, country, user_id))
        } else {
            Err(ApiError::Unauthorized)
        }
    }

    /// Decorator / Middleware: sends an authenticated GET request with proactive expiration check
    /// and automatic 401 retry-with-refresh.
    async fn send_authenticated_get(
        &self,
        url: &str,
        query: &[(&str, &str)],
    ) -> Result<reqwest::Response, ApiError> {
        // Proactive token refresh if session has expired
        {
            let is_expired = {
                let guard = self.session.read().await;
                guard.as_ref().is_some_and(|s| s.is_expired())
            };
            if is_expired && self.refresh_session().await.is_ok() {
                let _ = self.save_default_session().await;
            }
        }

        let (auth_header, _, _) = self.auth_context().await?;
        let resp = self
            .http
            .get(url)
            .query(query)
            .header("Authorization", &auth_header)
            .send()
            .await?;

        // Reactive retry if token was rejected with 401 Unauthorized
        if resp.status() == StatusCode::UNAUTHORIZED && self.refresh_session().await.is_ok() {
            let _ = self.save_default_session().await;
            if let Ok((new_header, _, _)) = self.auth_context().await {
                return self
                    .http
                    .get(url)
                    .query(query)
                    .header("Authorization", new_header)
                    .send()
                    .await
                    .map_err(ApiError::Network);
            }
        }

        Ok(resp)
    }

    /// Sends an authenticated POST request with form-encoded data.
    async fn send_authenticated_post_form(
        &self,
        url: &str,
        query: &[(&str, &str)],
        form: &[(&str, &str)],
    ) -> Result<reqwest::Response, ApiError> {
        // Proactive token refresh if session has expired
        {
            let is_expired = {
                let guard = self.session.read().await;
                guard.as_ref().is_some_and(|s| s.is_expired())
            };
            if is_expired && self.refresh_session().await.is_ok() {
                let _ = self.save_default_session().await;
            }
        }

        let (auth_header, _, _) = self.auth_context().await?;
        let resp = self
            .http
            .post(url)
            .query(query)
            .form(form)
            .header("Authorization", &auth_header)
            .send()
            .await?;

        // Reactive retry if token was rejected with 401 Unauthorized
        if resp.status() == StatusCode::UNAUTHORIZED && self.refresh_session().await.is_ok() {
            let _ = self.save_default_session().await;
            if let Ok((new_header, _, _)) = self.auth_context().await {
                return self
                    .http
                    .post(url)
                    .query(query)
                    .form(form)
                    .header("Authorization", new_header)
                    .send()
                    .await
                    .map_err(ApiError::Network);
            }
        }

        Ok(resp)
    }

    /// Sends an authenticated DELETE request.
    async fn send_authenticated_delete(
        &self,
        url: &str,
        query: &[(&str, &str)],
    ) -> Result<reqwest::Response, ApiError> {
        // Proactive token refresh if session has expired
        {
            let is_expired = {
                let guard = self.session.read().await;
                guard.as_ref().is_some_and(|s| s.is_expired())
            };
            if is_expired && self.refresh_session().await.is_ok() {
                let _ = self.save_default_session().await;
            }
        }

        let (auth_header, _, _) = self.auth_context().await?;
        let resp = self
            .http
            .delete(url)
            .query(query)
            .header("Authorization", &auth_header)
            .send()
            .await?;

        // Reactive retry if token was rejected with 401 Unauthorized
        if resp.status() == StatusCode::UNAUTHORIZED && self.refresh_session().await.is_ok() {
            let _ = self.save_default_session().await;
            if let Ok((new_header, _, _)) = self.auth_context().await {
                return self
                    .http
                    .delete(url)
                    .query(query)
                    .header("Authorization", new_header)
                    .send()
                    .await
                    .map_err(ApiError::Network);
            }
        }

        Ok(resp)
    }

    /// Retrieve metadata for a specific track by ID.
    pub async fn get_track(&self, track_id: u64) -> Result<Track, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let url = format!(
            "{}/tracks/{}",
            self.config.api_base_url.trim_end_matches('/'),
            track_id
        );

        let mut query = Vec::new();
        if let Some(ref c) = country {
            query.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_get(&url, &query).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let track: Track = serde_json::from_str(&body)?;
            Ok(track)
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Search tracks by query string.
    pub async fn search_tracks(&self, query: &str, limit: u32) -> Result<Vec<Track>, ApiError> {
        self.search_tracks_page(query, limit, 0)
            .await
            .map(|res| res.items)
    }

    async fn search_category_page<T: serde::de::DeserializeOwned>(
        &self,
        category: &str,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<SearchResult<T>, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let url = format!(
            "{}/search/{category}",
            self.config.api_base_url.trim_end_matches('/')
        );
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();

        let mut query_params = vec![
            ("query", query),
            ("limit", limit_str.as_str()),
            ("offset", offset_str.as_str()),
        ];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let res: SearchResult<T> = serde_json::from_str(&body)?;
            Ok(res)
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Search tracks with offset pagination.
    pub async fn search_tracks_page(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<SearchResult<Track>, ApiError> {
        self.search_category_page("tracks", query, limit, offset)
            .await
    }

    /// Search albums with offset pagination.
    pub async fn search_albums_page(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<SearchResult<Album>, ApiError> {
        self.search_category_page("albums", query, limit, offset)
            .await
    }

    /// Search artists with offset pagination.
    pub async fn search_artists_page(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<SearchResult<Artist>, ApiError> {
        self.search_category_page("artists", query, limit, offset)
            .await
    }

    /// Search playlists with offset pagination.
    pub async fn search_playlists_page(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<SearchResult<Playlist>, ApiError> {
        self.search_category_page("playlists", query, limit, offset)
            .await
    }

    /// Global multi-category search across tracks, albums, artists, and playlists.
    pub async fn search_all(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<GlobalSearchResult, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let url = format!("{}/search", self.config.api_base_url.trim_end_matches('/'));
        let limit_str = limit.to_string();

        let mut query_params = vec![("query", query), ("limit", limit_str.as_str())];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let res: GlobalSearchResult = serde_json::from_str(&body)?;
            Ok(res)
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve a paginated page of the user's favorite tracks with optional ordering.
    pub async fn get_favorite_tracks_page(
        &self,
        limit: u32,
        offset: u32,
        order: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<PaginatedPage<Track>, ApiError> {
        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let url = format!(
            "{}/users/{user_id}/favorites/tracks",
            self.config.api_base_url.trim_end_matches('/')
        );
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();

        let mut query_params = vec![
            ("limit", limit_str.as_str()),
            ("offset", offset_str.as_str()),
        ];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }
        if let Some(ord) = order {
            query_params.push(("order", ord));
            query_params.push(("orderDirection", order_direction.unwrap_or("DESC")));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let res: FavoriteTracksResponse = serde_json::from_str(&body)?;
            Ok(PaginatedPage {
                items: res
                    .items
                    .into_iter()
                    .map(|mut item| {
                        item.item.date_added = Some(item.created);
                        item.item
                    })
                    .collect(),
                offset: res.offset,
                limit: res.limit,
                total: res.total_number_of_items,
            })
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve the user's favorite tracks.
    pub async fn get_favorite_tracks(&self, limit: u32) -> Result<Vec<Track>, ApiError> {
        self.get_favorite_tracks_page(limit, 0, None, None)
            .await
            .map(|page| page.items)
    }

    /// Retrieve all of the user's favorite tracks, automatically paginating until all items are loaded.
    pub async fn get_all_favorite_tracks(
        &self,
        order: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<Vec<Track>, ApiError> {
        let mut all_tracks = Vec::new();
        let mut offset = 0u32;
        let limit = 1000u32;
        loop {
            let page = self
                .get_favorite_tracks_page(limit, offset, order, order_direction)
                .await?;
            let count = page.items.len();
            all_tracks.extend(page.items);
            offset += count as u32;
            if count == 0 || (offset as u64) >= page.total {
                break;
            }
        }
        Ok(all_tracks)
    }

    /// Retrieve all of the user's favorite tracks in an ultra-lightweight compact representation for search indexing.
    pub async fn get_all_compact_tracks(&self) -> Result<Vec<CompactTrack>, ApiError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactItemResponse {
            total_number_of_items: u64,
            items: Vec<CompactItemWrapper>,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactItemWrapper {
            created: Option<String>,
            item: CompactTrackData,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactTrackData {
            id: u64,
            title: String,
            duration: u64,
            #[serde(default)]
            artist: Option<CompactArtistData>,
            #[serde(default)]
            artists: Vec<CompactArtistData>,
            #[serde(default)]
            album: Option<CompactAlbumData>,
            #[serde(default)]
            audio_quality: Option<AudioQuality>,
            #[serde(default)]
            media_metadata: Option<MediaMetadata>,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactArtistData {
            id: u64,
            name: String,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactAlbumData {
            id: u64,
            title: String,
            #[serde(default)]
            cover: Option<String>,
        }

        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let base_url = format!(
            "{}/users/{user_id}/favorites/tracks",
            self.config.api_base_url.trim_end_matches('/')
        );

        let mut artist_pool: HashMap<String, Arc<str>> = HashMap::new();
        let mut album_pool: HashMap<String, Arc<str>> = HashMap::new();
        let mut all_tracks = Vec::new();
        let mut offset = 0u32;
        let limit = 1000u32;

        loop {
            let offset_str = offset.to_string();
            let limit_str = limit.to_string();
            let mut query_params = vec![
                ("limit", limit_str.as_str()),
                ("offset", offset_str.as_str()),
            ];
            if let Some(ref c) = country {
                query_params.push(("countryCode", c.as_str()));
            }

            let resp = self
                .send_authenticated_get(&base_url, &query_params)
                .await?;
            let status = resp.status();
            let body = resp.text().await?;
            if !status.is_success() {
                return Err(ApiError::from_http_response(status.as_u16(), body));
            }

            let parsed: CompactItemResponse = serde_json::from_str(&body)?;
            let total = parsed.total_number_of_items;
            let count = parsed.items.len();

            for wrapper in parsed.items {
                let item = wrapper.item;
                let artist_pairs: Vec<(u64, String)> =
                    item.artists.into_iter().map(|a| (a.id, a.name)).collect();
                let (artist_id, artist_name, artists_display, artists) = intern_compact_artists(
                    item.artist.map(|a| (a.id, a.name)),
                    artist_pairs,
                    &mut artist_pool,
                );

                let album_id = item.album.as_ref().map(|a| a.id);
                let album_cover = item
                    .album
                    .as_ref()
                    .and_then(|a| a.cover.as_ref())
                    .map(|c| Arc::from(c.as_str()));
                let album_title = item
                    .album
                    .map(|a| {
                        album_pool
                            .entry(a.title)
                            .or_insert_with_key(|k| Arc::from(k.as_str()))
                            .clone()
                    })
                    .unwrap_or_else(|| Arc::from("Unknown Album"));

                let date_added = wrapper.created.map(|d| Arc::from(d.as_str()));
                let title: Arc<str> = Arc::from(item.title.as_str());

                let search_key: Arc<str> = Arc::from(
                    format!("{} {} {}", title, artists_display, album_title)
                        .to_lowercase()
                        .as_str(),
                );

                all_tracks.push(CompactTrack {
                    id: item.id,
                    title,
                    duration: item.duration,
                    artist_id,
                    artist_name,
                    artists_display,
                    artists,
                    album_id,
                    album_title,
                    album_cover,
                    date_added,
                    audio_quality: item.audio_quality,
                    media_metadata: item.media_metadata,
                    search_key,
                });
            }

            offset += count as u32;
            if count == 0 || (offset as u64) >= total {
                break;
            }
        }

        Ok(all_tracks)
    }

    /// Add a track to the authenticated user's favorite tracks collection.
    pub async fn add_favorite_track(&self, track_id: u64) -> Result<(), ApiError> {
        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let url = format!(
            "{}/users/{user_id}/favorites/tracks",
            self.config.api_base_url.trim_end_matches('/')
        );

        let mut query = Vec::new();
        if let Some(ref c) = country {
            query.push(("countryCode", c.as_str()));
        }

        let track_id_str = track_id.to_string();
        let form_params = [("trackId", track_id_str.as_str())];

        let resp = self
            .send_authenticated_post_form(&url, &query, &form_params)
            .await?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            let body = resp.text().await.unwrap_or_default();
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Remove a track from the authenticated user's favorite tracks collection.
    pub async fn remove_favorite_track(&self, track_id: u64) -> Result<(), ApiError> {
        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let url = format!(
            "{}/users/{user_id}/favorites/tracks/{}",
            self.config.api_base_url.trim_end_matches('/'),
            track_id
        );

        let mut query = Vec::new();
        if let Some(ref c) = country {
            query.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_delete(&url, &query).await?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            let body = resp.text().await.unwrap_or_default();
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve a paginated page of the user's favorite albums with optional ordering.
    pub async fn get_favorite_albums_page(
        &self,
        limit: u32,
        offset: u32,
        order: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<PaginatedPage<Album>, ApiError> {
        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let url = format!(
            "{}/users/{user_id}/favorites/albums",
            self.config.api_base_url.trim_end_matches('/')
        );
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();

        let mut query_params = vec![
            ("limit", limit_str.as_str()),
            ("offset", offset_str.as_str()),
        ];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }
        if let Some(ord) = order {
            query_params.push(("order", ord));
            query_params.push(("orderDirection", order_direction.unwrap_or("DESC")));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let res: FavoriteAlbumsResponse = serde_json::from_str(&body)?;
            Ok(PaginatedPage {
                items: res.items.into_iter().map(|item| item.item).collect(),
                offset: res.offset,
                limit: res.limit,
                total: res.total_number_of_items,
            })
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve the user's favorite albums.
    pub async fn get_favorite_albums(&self, limit: u32) -> Result<Vec<Album>, ApiError> {
        self.get_favorite_albums_page(limit, 0, None, None)
            .await
            .map(|page| page.items)
    }

    /// Retrieve all of the user's favorite albums, automatically paginating until all items are loaded.
    pub async fn get_all_favorite_albums(
        &self,
        order: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<Vec<Album>, ApiError> {
        let mut all_albums = Vec::new();
        let mut offset = 0u32;
        let limit = 1000u32;
        loop {
            let page = self
                .get_favorite_albums_page(limit, offset, order, order_direction)
                .await?;
            let count = page.items.len();
            all_albums.extend(page.items);
            offset += count as u32;
            if count == 0 || (offset as u64) >= page.total {
                break;
            }
        }
        Ok(all_albums)
    }

    /// Retrieve all of the user's favorite albums in an ultra-lightweight compact representation for search indexing.
    pub async fn get_all_compact_albums(&self) -> Result<Vec<CompactAlbum>, ApiError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactAlbumResponse {
            total_number_of_items: u64,
            items: Vec<CompactAlbumWrapper>,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactAlbumWrapper {
            item: CompactAlbumItemData,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactAlbumItemData {
            id: u64,
            title: String,
            #[serde(default)]
            cover: Option<String>,
            #[serde(default)]
            artist: Option<CompactAlbumArtistData>,
            #[serde(default)]
            artists: Vec<CompactAlbumArtistData>,
            #[serde(default)]
            release_date: Option<String>,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactAlbumArtistData {
            id: u64,
            name: String,
        }

        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let base_url = format!(
            "{}/users/{user_id}/favorites/albums",
            self.config.api_base_url.trim_end_matches('/')
        );

        let mut artist_pool: HashMap<String, Arc<str>> = HashMap::new();
        let mut all_albums = Vec::new();
        let mut offset = 0u32;
        let limit = 1000u32;

        loop {
            let offset_str = offset.to_string();
            let limit_str = limit.to_string();
            let mut query_params = vec![
                ("limit", limit_str.as_str()),
                ("offset", offset_str.as_str()),
            ];
            if let Some(ref c) = country {
                query_params.push(("countryCode", c.as_str()));
            }

            let resp = self
                .send_authenticated_get(&base_url, &query_params)
                .await?;
            let status = resp.status();
            let body = resp.text().await?;
            if !status.is_success() {
                return Err(ApiError::from_http_response(status.as_u16(), body));
            }

            let parsed: CompactAlbumResponse = serde_json::from_str(&body)?;
            let total = parsed.total_number_of_items;
            let count = parsed.items.len();

            for wrapper in parsed.items {
                let item = wrapper.item;
                let artist_pairs: Vec<(u64, String)> =
                    item.artists.into_iter().map(|a| (a.id, a.name)).collect();
                let (artist_id, artist_name, artists_display, artists) = intern_compact_artists(
                    item.artist.map(|a| (a.id, a.name)),
                    artist_pairs,
                    &mut artist_pool,
                );

                let cover = item.cover.map(|c| Arc::from(c.as_str()));
                let release_year = item
                    .release_date
                    .as_deref()
                    .and_then(|d| d.get(0..4))
                    .map(Arc::from);
                let title: Arc<str> = Arc::from(item.title.as_str());

                let search_key: Arc<str> = Arc::from(
                    format!(
                        "{} {} {}",
                        title,
                        artists_display,
                        release_year.as_deref().unwrap_or("")
                    )
                    .to_lowercase()
                    .as_str(),
                );

                all_albums.push(CompactAlbum {
                    id: item.id,
                    title,
                    artist_id,
                    artist_name,
                    artists_display,
                    artists,
                    cover,
                    release_year,
                    search_key,
                });
            }

            offset += count as u32;
            if count == 0 || (offset as u64) >= total {
                break;
            }
        }

        Ok(all_albums)
    }

    /// Retrieve all favorite track IDs for the authenticated user with lightweight deserialization.
    pub async fn get_all_favorite_track_ids(&self) -> Result<HashSet<u64>, ApiError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct IdOnlyItem {
            id: u64,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct IdOnlyWrapper {
            item: IdOnlyItem,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct IdOnlyResponse {
            total_number_of_items: u64,
            items: Vec<IdOnlyWrapper>,
        }

        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let base_url = format!(
            "{}/users/{user_id}/favorites/tracks",
            self.config.api_base_url.trim_end_matches('/')
        );

        let mut all_ids = HashSet::new();
        let mut offset = 0u32;
        let limit = 10000u32;

        loop {
            let offset_str = offset.to_string();
            let limit_str = limit.to_string();
            let mut query_params = vec![
                ("limit", limit_str.as_str()),
                ("offset", offset_str.as_str()),
            ];
            if let Some(ref c) = country {
                query_params.push(("countryCode", c.as_str()));
            }

            let resp = self
                .send_authenticated_get(&base_url, &query_params)
                .await?;
            let status = resp.status();
            let body = resp.text().await?;
            if !status.is_success() {
                return Err(ApiError::from_http_response(status.as_u16(), body));
            }

            let parsed: IdOnlyResponse = serde_json::from_str(&body)?;
            let total = parsed.total_number_of_items;
            let batch_len = parsed.items.len();
            for wrapper in parsed.items {
                all_ids.insert(wrapper.item.id);
            }

            offset += batch_len as u32;
            if batch_len == 0 || (offset as u64) >= total {
                break;
            }
        }

        Ok(all_ids)
    }

    /// Retrieve all favorite album IDs for the authenticated user with lightweight deserialization.
    pub async fn get_all_favorite_album_ids(&self) -> Result<HashSet<u64>, ApiError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct IdOnlyItem {
            id: u64,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct IdOnlyWrapper {
            item: IdOnlyItem,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct IdOnlyResponse {
            total_number_of_items: u64,
            items: Vec<IdOnlyWrapper>,
        }

        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let base_url = format!(
            "{}/users/{user_id}/favorites/albums",
            self.config.api_base_url.trim_end_matches('/')
        );

        let mut all_ids = HashSet::new();
        let mut offset = 0u32;
        let limit = 10000u32;

        loop {
            let offset_str = offset.to_string();
            let limit_str = limit.to_string();
            let mut query_params = vec![
                ("limit", limit_str.as_str()),
                ("offset", offset_str.as_str()),
            ];
            if let Some(ref c) = country {
                query_params.push(("countryCode", c.as_str()));
            }

            let resp = self
                .send_authenticated_get(&base_url, &query_params)
                .await?;
            let status = resp.status();
            let body = resp.text().await?;
            if !status.is_success() {
                return Err(ApiError::from_http_response(status.as_u16(), body));
            }

            let parsed: IdOnlyResponse = serde_json::from_str(&body)?;
            let total = parsed.total_number_of_items;
            let batch_len = parsed.items.len();
            for wrapper in parsed.items {
                all_ids.insert(wrapper.item.id);
            }

            offset += batch_len as u32;
            if batch_len == 0 || (offset as u64) >= total {
                break;
            }
        }

        Ok(all_ids)
    }

    /// Add an album to the authenticated user's favorite albums collection.
    pub async fn add_favorite_album(&self, album_id: u64) -> Result<(), ApiError> {
        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let url = format!(
            "{}/users/{user_id}/favorites/albums",
            self.config.api_base_url.trim_end_matches('/')
        );

        let mut query = Vec::new();
        if let Some(ref c) = country {
            query.push(("countryCode", c.as_str()));
        }

        let album_id_str = album_id.to_string();
        let form_params = [("albumId", album_id_str.as_str())];

        let resp = self
            .send_authenticated_post_form(&url, &query, &form_params)
            .await?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            let body = resp.text().await.unwrap_or_default();
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Remove an album from the authenticated user's favorite albums collection.
    pub async fn remove_favorite_album(&self, album_id: u64) -> Result<(), ApiError> {
        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let url = format!(
            "{}/users/{user_id}/favorites/albums/{}",
            self.config.api_base_url.trim_end_matches('/'),
            album_id
        );

        let mut query = Vec::new();
        if let Some(ref c) = country {
            query.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_delete(&url, &query).await?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            let body = resp.text().await.unwrap_or_default();
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve the tracks of an album.
    pub async fn get_album_tracks(&self, album_id: u64) -> Result<Vec<Track>, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let base = self.config.api_base_url.trim_end_matches('/');
        let mut query_params = vec![("limit", "100")];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }

        let endpoints = [
            format!("{base}/albums/{album_id}/tracks"),
            format!("{base}/albums/{album_id}/items"),
        ];

        let mut last_err = None;
        for url in &endpoints {
            match self.send_authenticated_get(url, &query_params).await {
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    if status.is_success() {
                        if let Ok(res) = serde_json::from_str::<AlbumTracksResponse>(&body) {
                            let tracks = res.items.into_iter().map(|e| e.into_track()).collect();
                            return Ok(tracks);
                        }
                    } else {
                        last_err = Some(ApiError::from_http_response(status.as_u16(), body));
                    }
                }
                Err(e) => {
                    last_err = Some(e);
                }
            }
        }

        Err(last_err.unwrap_or(ApiError::Unauthorized))
    }

    /// Retrieve full metadata for a single album by its ID.
    pub async fn get_album(&self, album_id: u64) -> Result<Album, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let base = self.config.api_base_url.trim_end_matches('/');
        let url = format!("{base}/albums/{album_id}");
        let mut query_params = Vec::new();
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let album: Album = serde_json::from_str(&body)?;
            Ok(album)
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve a paginated page of the user's favorite artists with optional ordering.
    pub async fn get_favorite_artists_page(
        &self,
        limit: u32,
        offset: u32,
        order: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<PaginatedPage<Artist>, ApiError> {
        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let url = format!(
            "{}/users/{user_id}/favorites/artists",
            self.config.api_base_url.trim_end_matches('/')
        );
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();

        let mut query_params = vec![
            ("limit", limit_str.as_str()),
            ("offset", offset_str.as_str()),
        ];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }
        if let Some(ord) = order {
            query_params.push(("order", ord));
            query_params.push(("orderDirection", order_direction.unwrap_or("DESC")));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let res: FavoriteArtistsResponse = serde_json::from_str(&body)?;
            Ok(PaginatedPage {
                items: res.items.into_iter().map(|item| item.item).collect(),
                offset: res.offset,
                limit: res.limit,
                total: res.total_number_of_items,
            })
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve the user's favorite artists.
    pub async fn get_favorite_artists(&self, limit: u32) -> Result<Vec<Artist>, ApiError> {
        self.get_favorite_artists_page(limit, 0, None, None)
            .await
            .map(|page| page.items)
    }

    /// Retrieve all of the user's favorite artists, automatically paginating until all items are loaded.
    pub async fn get_all_favorite_artists(&self) -> Result<Vec<Artist>, ApiError> {
        let mut all_artists = Vec::new();
        let mut offset = 0u32;
        let limit = 1000u32;
        loop {
            let page = self
                .get_favorite_artists_page(limit, offset, None, None)
                .await?;
            let count = page.items.len();
            all_artists.extend(page.items);
            offset += count as u32;
            if count == 0 || (offset as u64) >= page.total {
                break;
            }
        }
        Ok(all_artists)
    }

    /// Retrieve all of the user's favorite artists in an ultra-lightweight compact representation for search indexing.
    pub async fn get_all_compact_artists(&self) -> Result<Vec<CompactArtist>, ApiError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactArtistResponse {
            total_number_of_items: u64,
            items: Vec<CompactArtistWrapper>,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactArtistWrapper {
            item: CompactArtistItemData,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CompactArtistItemData {
            id: u64,
            name: String,
            #[serde(default)]
            picture: Option<String>,
        }

        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let base_url = format!(
            "{}/users/{user_id}/favorites/artists",
            self.config.api_base_url.trim_end_matches('/')
        );

        let mut all_artists = Vec::new();
        let mut offset = 0u32;
        let limit = 1000u32;

        loop {
            let offset_str = offset.to_string();
            let limit_str = limit.to_string();
            let mut query_params = vec![
                ("limit", limit_str.as_str()),
                ("offset", offset_str.as_str()),
            ];
            if let Some(ref c) = country {
                query_params.push(("countryCode", c.as_str()));
            }

            let resp = self
                .send_authenticated_get(&base_url, &query_params)
                .await?;
            let status = resp.status();
            let body = resp.text().await?;
            if !status.is_success() {
                return Err(ApiError::from_http_response(status.as_u16(), body));
            }

            let parsed: CompactArtistResponse = serde_json::from_str(&body)?;
            let total = parsed.total_number_of_items;
            let count = parsed.items.len();

            for wrapper in parsed.items {
                let item = wrapper.item;
                let name: Arc<str> = Arc::from(item.name.as_str());
                let picture = item.picture.map(|p| Arc::from(p.as_str()));
                let search_key: Arc<str> = Arc::from(name.to_lowercase().as_str());

                all_artists.push(CompactArtist {
                    id: item.id,
                    name,
                    picture,
                    search_key,
                });
            }

            offset += count as u32;
            if count == 0 || (offset as u64) >= total {
                break;
            }
        }

        Ok(all_artists)
    }

    /// Retrieve metadata (including picture hash) for a single artist by ID.
    pub async fn get_artist(&self, artist_id: u64) -> Result<Artist, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let url = format!(
            "{}/artists/{}",
            self.config.api_base_url.trim_end_matches('/'),
            artist_id
        );
        let mut query_params = Vec::new();
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let artist: Artist = serde_json::from_str(&body)?;
            Ok(artist)
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve biography text for an artist. Returns Ok(None) if not found or 404.
    pub async fn get_artist_bio(&self, artist_id: u64) -> Result<Option<String>, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let url = format!(
            "{}/artists/{}/bio",
            self.config.api_base_url.trim_end_matches('/'),
            artist_id
        );
        let mut query_params = Vec::new();
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let body = resp.text().await?;
        if status.is_success() {
            let bio: ArtistBio = serde_json::from_str(&body)?;
            let text = bio.text.or(bio.summary).map(|t| sanitize_bio_markup(&t));
            Ok(text)
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve top tracks for an artist.
    pub async fn get_artist_top_tracks(
        &self,
        artist_id: u64,
        limit: u32,
    ) -> Result<Vec<Track>, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let url = format!(
            "{}/artists/{}/toptracks",
            self.config.api_base_url.trim_end_matches('/'),
            artist_id
        );
        let limit_str = limit.to_string();
        let mut query_params = vec![("limit", limit_str.as_str())];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }

        let resp = self.send_authenticated_get(&url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let res: ArtistTracksResponse = serde_json::from_str(&body)?;
            Ok(res.items)
        } else {
            Err(ApiError::from_http_response(status.as_u16(), body))
        }
    }

    /// Retrieve albums for an artist across all release types (Albums, EPs, Singles, Compilations).
    /// Concurrently queries `filter=ALBUMS`, `filter=EPSANDSINGLES`, and `filter=COMPILATIONS`,
    /// de-duplicates, and strictly retains releases where the queried artist is the primary artist
    /// or a co-headliner (preventing foreign artist releases like Silby from showing up under TOOL).
    pub async fn get_artist_albums(
        &self,
        artist_id: u64,
        limit: u32,
    ) -> Result<Vec<Album>, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let url = format!(
            "{}/artists/{}/albums",
            self.config.api_base_url.trim_end_matches('/'),
            artist_id
        );
        let limit_str = limit.to_string();
        let mut query_params_albums = vec![("limit", limit_str.as_str()), ("filter", "ALBUMS")];
        let mut query_params_eps = vec![("limit", limit_str.as_str()), ("filter", "EPSANDSINGLES")];
        let mut query_params_comp = vec![("limit", limit_str.as_str()), ("filter", "COMPILATIONS")];
        if let Some(ref c) = country {
            query_params_albums.push(("countryCode", c.as_str()));
            query_params_eps.push(("countryCode", c.as_str()));
            query_params_comp.push(("countryCode", c.as_str()));
        }

        let (resp_albums_res, resp_eps_res, resp_comp_res) = tokio::join!(
            self.send_authenticated_get(&url, &query_params_albums),
            self.send_authenticated_get(&url, &query_params_eps),
            self.send_authenticated_get(&url, &query_params_comp),
        );

        let mut all_items: Vec<Album> = Vec::new();
        let mut seen_ids: std::collections::HashSet<u64> = std::collections::HashSet::new();

        // 1. Studio Albums
        if let Ok(resp_albums) = resp_albums_res {
            if resp_albums.status().is_success() {
                if let Ok(body) = resp_albums.text().await {
                    if let Ok(res_albums) = serde_json::from_str::<ArtistAlbumsResponse>(&body) {
                        for mut album in res_albums.items {
                            if album.album_type.is_none() {
                                album.album_type = Some("ALBUM".to_string());
                            }
                            if seen_ids.insert(album.id) {
                                all_items.push(album);
                            }
                        }
                    }
                }
            }
        }

        // 2. EPs and Singles
        if let Ok(resp_eps) = resp_eps_res {
            if resp_eps.status().is_success() {
                if let Ok(body) = resp_eps.text().await {
                    if let Ok(res_eps) = serde_json::from_str::<ArtistAlbumsResponse>(&body) {
                        for mut album in res_eps.items {
                            if album.album_type.is_none() {
                                album.album_type = Some("EP".to_string());
                            }
                            if seen_ids.insert(album.id) {
                                all_items.push(album);
                            }
                        }
                    }
                }
            }
        }

        // 3. Compilations
        if let Ok(resp_comp) = resp_comp_res {
            if resp_comp.status().is_success() {
                if let Ok(body) = resp_comp.text().await {
                    if let Ok(res_comp) = serde_json::from_str::<ArtistAlbumsResponse>(&body) {
                        for mut album in res_comp.items {
                            if album.album_type.is_none()
                                || album.album_type.as_deref() == Some("ALBUM")
                            {
                                album.album_type = Some("COMPILATION".to_string());
                            }
                            if seen_ids.insert(album.id) {
                                all_items.push(album);
                            }
                        }
                    }
                }
            }
        }

        // 4. Strict Artist Release Filter:
        // Ensure that releases where the queried artist is merely a single-track feature
        // or guest appearance on another artist's release are excluded from their main discography.
        all_items.retain(|album| {
            if album.artist.is_some() || !album.artists.is_empty() {
                album.artist.as_ref().map(|a| a.id) == Some(artist_id)
                    || album.artists.iter().any(|a| a.id == artist_id)
            } else {
                true
            }
        });

        // 5. Sort albums by release date descending (newest first)
        all_items.sort_by(|a, b| b.release_date.cmp(&a.release_date));
        Ok(all_items)
    }

    /// Retrieve playback info and streaming manifest for a track.
    pub async fn get_track_playback_info(
        &self,
        track_id: u64,
        quality: AudioQuality,
    ) -> Result<PlaybackInfo, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let base = self.config.api_base_url.trim_end_matches('/');
        let q_str = quality.api_str();

        let mut query_params = vec![
            ("audioquality", q_str),
            ("playbackmode", "STREAM"),
            ("assetpresentation", "FULL"),
        ];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }

        let endpoints = [
            format!("{base}/tracks/{track_id}/playbackinfopostpaywall"),
            format!("{base}/tracks/{track_id}/playbackinfopostpaywall/v4"),
            format!("{base}/tracks/{track_id}/playbackinfo"),
            format!("https://tidal.com/v1/tracks/{track_id}/playbackinfo"),
        ];

        let mut last_error = None;

        for url in &endpoints {
            match self.send_authenticated_get(url, &query_params).await {
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    if status.is_success() {
                        match serde_json::from_str::<PlaybackInfo>(&body) {
                            Ok(info) => return Ok(info),
                            Err(e) => {
                                warn!("Failed to parse PlaybackInfo from {url}: {e}");
                                last_error = Some(ApiError::UnexpectedResponse {
                                    status: status.as_u16(),
                                    body,
                                });
                            }
                        }
                    } else {
                        let err = ApiError::from_http_response(status.as_u16(), body);
                        if matches!(err, ApiError::Unauthorized) {
                            // Short-circuit immediately on authentication failure
                            return Err(err);
                        }
                        last_error = Some(err);
                    }
                }
                Err(e) => {
                    if matches!(e, ApiError::Unauthorized) {
                        return Err(e);
                    }
                    last_error = Some(e);
                }
            }
        }

        Err(last_error.unwrap_or(ApiError::Unauthorized))
    }

    /// Retrieve a playable direct audio stream URL for a track.
    pub async fn get_stream_url(
        &self,
        track_id: u64,
        quality: AudioQuality,
    ) -> Result<String, ApiError> {
        let playback_info = self.get_track_playback_info(track_id, quality).await?;
        let stream = playback_info.decode_stream()?;
        match stream {
            PlaybackStream::Direct { url, .. } => Ok(url),
            PlaybackStream::Dash { manifest_xml } => {
                // If DASH manifest contains direct HTTP URL, extract first
                if let Some(start) = manifest_xml
                    .find("http://")
                    .or_else(|| manifest_xml.find("https://"))
                {
                    if let Some(end) = manifest_xml[start..].find(&['"', '<', '\'', ' '][..]) {
                        return Ok(manifest_xml[start..start + end].to_string());
                    }
                }
                Err(ApiError::UnexpectedResponse {
                    status: 200,
                    body: "DASH manifest requires segment demuxing".into(),
                })
            }
        }
    }

    /// Retrieve playlist and folder items for a folder (e.g. "root" or a folder UUID).
    pub async fn get_collection_playlists_and_folders(
        &self,
        folder_id: &str,
        cursor: Option<&str>,
    ) -> Result<FolderCollectionResponse, ApiError> {
        let (_, country, _) = self.auth_context().await?;
        let base_url = "https://api.tidal.com/v2/my-collection/playlists/folders";
        let mut query_params = vec![("folderId", folder_id), ("limit", "50")];
        if let Some(ref c) = country {
            query_params.push(("countryCode", c.as_str()));
        }
        if let Some(cur) = cursor {
            query_params.push(("cursor", cur));
        }

        let resp = self.send_authenticated_get(base_url, &query_params).await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(ApiError::from_http_response(status.as_u16(), body));
        }

        let parsed: FolderCollectionResponse = serde_json::from_str(&body)?;
        Ok(parsed)
    }

    /// Retrieve all playlist and folder items for a folder by traversing cursors.
    pub async fn get_all_folder_items(
        &self,
        folder_id: &str,
    ) -> Result<Vec<PlaylistItem>, ApiError> {
        let mut all_items = Vec::new();
        let mut cursor: Option<String> = None;

        loop {
            let res = self
                .get_collection_playlists_and_folders(folder_id, cursor.as_deref())
                .await?;
            let count = res.items.len();
            for raw in res.items {
                if let Ok(item) = raw.into_playlist_item() {
                    all_items.push(item);
                }
            }

            if count == 0 || res.cursor.is_none() || res.cursor == cursor {
                break;
            }
            cursor = res.cursor;
        }

        Ok(all_items)
    }

    /// Retrieve tracks for a playlist.
    pub async fn get_playlist_tracks(&self, playlist_uuid: &str) -> Result<Vec<Track>, ApiError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct PlaylistTracksPayload {
            pub items: Vec<Track>,
            pub total_number_of_items: u64,
        }

        let (_, country, _) = self.auth_context().await?;
        let base = self.config.api_base_url.trim_end_matches('/');
        let url = format!("{base}/playlists/{playlist_uuid}/tracks");

        let mut all_tracks = Vec::new();
        let mut offset = 0u32;
        let limit = 100u32;

        loop {
            let offset_str = offset.to_string();
            let limit_str = limit.to_string();
            let mut query_params = vec![
                ("limit", limit_str.as_str()),
                ("offset", offset_str.as_str()),
            ];
            if let Some(ref c) = country {
                query_params.push(("countryCode", c.as_str()));
            }

            let resp = self.send_authenticated_get(&url, &query_params).await?;
            let status = resp.status();
            let body = resp.text().await?;
            if !status.is_success() {
                return Err(ApiError::from_http_response(status.as_u16(), body));
            }

            let payload: PlaylistTracksPayload = serde_json::from_str(&body)?;
            let total = payload.total_number_of_items;
            let count = payload.items.len();
            all_tracks.extend(payload.items);

            offset += count as u32;
            if count == 0 || (offset as u64) >= total {
                break;
            }
        }

        Ok(all_tracks)
    }

    /// Create a new playlist.
    pub async fn create_playlist(
        &self,
        title: &str,
        description: &str,
    ) -> Result<Playlist, ApiError> {
        let (token, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let base = self.config.api_base_url.trim_end_matches('/');
        let mut url = format!("{base}/users/{user_id}/playlists");
        if let Some(c) = country {
            url.push_str(&format!("?countryCode={c}"));
        }

        let form_params = [("title", title), ("description", description)];

        let req = self
            .http
            .post(&url)
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
            .form(&form_params);

        let resp = req.send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(ApiError::from_http_response(status.as_u16(), body));
        }

        let playlist: Playlist = serde_json::from_str(&body)?;
        Ok(playlist)
    }

    /// Retrieve all playlists owned/editable by the authenticated user.
    pub async fn get_user_playlists(&self) -> Result<Vec<Playlist>, ApiError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct UserPlaylistsPayload {
            pub items: Vec<Playlist>,
            pub total_number_of_items: u64,
        }

        let (_, country, user_id) = self.auth_context().await?;
        let user_id = user_id.ok_or(ApiError::Unauthorized)?;
        let base = self.config.api_base_url.trim_end_matches('/');
        let url = format!("{base}/users/{user_id}/playlists");

        let mut all_playlists = Vec::new();
        let mut offset = 0u32;
        let limit = 50u32;

        loop {
            let offset_str = offset.to_string();
            let limit_str = limit.to_string();
            let mut query_params = vec![
                ("limit", limit_str.as_str()),
                ("offset", offset_str.as_str()),
                ("order", "DATE"),
                ("orderDirection", "DESC"),
            ];
            if let Some(ref c) = country {
                query_params.push(("countryCode", c.as_str()));
            }

            let resp = self.send_authenticated_get(&url, &query_params).await?;
            let status = resp.status();
            let body = resp.text().await?;
            if !status.is_success() {
                return Err(ApiError::from_http_response(status.as_u16(), body));
            }

            let payload: UserPlaylistsPayload = serde_json::from_str(&body)?;
            let total = payload.total_number_of_items;
            let count = payload.items.len();
            all_playlists.extend(payload.items);

            offset += count as u32;
            if count == 0 || (offset as u64) >= total {
                break;
            }
        }

        Ok(all_playlists)
    }

    /// Add one or more tracks to a playlist using Tidal's optimistic concurrency `ETag` (`If-None-Match`).
    ///
    /// When `allow_duplicates` is `false` (`onDupes=FAIL`), returns
    /// [`ApiError::DuplicatePlaylistTrack`] if the server reports any track already exists.
    pub async fn add_tracks_to_playlist(
        &self,
        playlist_uuid: &str,
        track_ids: &[u64],
        allow_duplicates: bool,
    ) -> Result<(), ApiError> {
        if track_ids.is_empty() {
            return Ok(());
        }

        let (token, country, _) = self.auth_context().await?;
        let base = self.config.api_base_url.trim_end_matches('/');

        let meta_url = format!("{base}/playlists/{playlist_uuid}");
        let mut meta_query = Vec::new();
        if let Some(ref c) = country {
            meta_query.push(("countryCode", c.as_str()));
        }
        let meta_resp = self.send_authenticated_get(&meta_url, &meta_query).await?;
        let meta_status = meta_resp.status();
        let etag = meta_resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        if !meta_status.is_success() {
            let meta_body = meta_resp.text().await?;
            return Err(ApiError::from_http_response(
                meta_status.as_u16(),
                meta_body,
            ));
        }

        let mut items_url = format!("{base}/playlists/{playlist_uuid}/items");
        if let Some(ref c) = country {
            items_url.push_str(&format!("?countryCode={c}"));
        }

        let track_ids_str = track_ids
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let on_dupes = if allow_duplicates { "ADD" } else { "FAIL" };
        let form_params = [("trackIds", track_ids_str.as_str()), ("onDupes", on_dupes)];

        let mut req = self
            .http
            .post(&items_url)
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
            .form(&form_params);

        if let Some(etag_val) = etag {
            req = req.header(reqwest::header::IF_NONE_MATCH, etag_val);
        }

        let resp = req.send().await?;
        let status = resp.status();
        let body = resp.text().await?;

        if !status.is_success() {
            let status_code = status.as_u16();
            if !allow_duplicates && status_code == 409 {
                return Err(ApiError::DuplicatePlaylistTrack);
            }
            if !allow_duplicates
                && status_code == 412
                && body.to_ascii_lowercase().contains("duplicate")
            {
                return Err(ApiError::DuplicatePlaylistTrack);
            }
            return Err(ApiError::from_http_response(status_code, body));
        }

        Ok(())
    }

    /// Add a single track to a playlist using Tidal's optimistic concurrency `ETag` (`If-None-Match`).
    ///
    /// When `allow_duplicates` is `false` (`onDupes=FAIL`), returns
    /// [`ApiError::DuplicatePlaylistTrack`] if the server reports the track already exists.
    pub async fn add_track_to_playlist(
        &self,
        playlist_uuid: &str,
        track_id: u64,
        allow_duplicates: bool,
    ) -> Result<(), ApiError> {
        self.add_tracks_to_playlist(playlist_uuid, &[track_id], allow_duplicates)
            .await
    }

    /// Create a new folder.
    pub async fn create_folder(&self, name: &str) -> Result<(), ApiError> {
        let (token, country, _) = self.auth_context().await?;
        let mut url =
            "https://api.tidal.com/v2/my-collection/playlists/folders/create-folder".to_string();
        if let Some(c) = country {
            url.push_str(&format!("?countryCode={c}"));
        }

        let form_params = [("name", name)];

        let req = self
            .http
            .put(&url)
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
            .form(&form_params);

        let resp = req.send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(ApiError::from_http_response(status.as_u16(), body));
        }

        Ok(())
    }
}
