use serde::{Deserialize, Serialize};

use super::track::format_date_added;

/// Tidal Playlist Creator.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistCreator {
    pub id: Option<u64>,
    pub name: Option<String>,
}

/// Tidal Playlist metadata model.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub uuid: String,
    pub title: String,
    pub description: Option<String>,
    pub creator: Option<PlaylistCreator>,
    pub duration: Option<u64>,
    pub number_of_tracks: Option<u32>,
    pub number_of_videos: Option<u32>,
    pub image: Option<String>,
    pub square_image: Option<String>,
    pub custom_image_url: Option<String>,
    pub created: Option<String>,
    pub last_updated: Option<String>,
}

impl Playlist {
    #[inline]
    pub fn creator_name(&self) -> &str {
        self.creator
            .as_ref()
            .and_then(|c| c.name.as_deref())
            .unwrap_or("Tidal")
    }

    pub fn cover_url(&self, size: u32) -> Option<String> {
        self.square_image
            .as_ref()
            .or(self.image.as_ref())
            .map(|hash| {
                format!(
                    "https://resources.tidal.com/images/{}/{size}x{size}.jpg",
                    hash.replace('-', "/")
                )
            })
    }

    pub fn formatted_date_added(&self) -> String {
        self.created
            .as_deref()
            .map(format_date_added)
            .unwrap_or_else(|| "—".to_string())
    }

    pub fn formatted_date_updated(&self) -> String {
        self.last_updated
            .as_deref()
            .map(format_date_added)
            .unwrap_or_else(|| "—".to_string())
    }
}

/// Tidal Folder metadata model.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub total_number_of_items: u32,
    pub created_at: Option<String>,
    pub last_modified_at: Option<String>,
}

impl Folder {
    pub fn formatted_date_added(&self) -> String {
        self.created_at
            .as_deref()
            .map(format_date_added)
            .unwrap_or_else(|| "—".to_string())
    }

    pub fn formatted_date_updated(&self) -> String {
        self.last_modified_at
            .as_deref()
            .map(format_date_added)
            .unwrap_or_else(|| "—".to_string())
    }
}

/// Unified Item representing either a Playlist or a Folder in the collection hierarchy.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "itemType", content = "data")]
pub enum PlaylistItem {
    #[serde(rename = "PLAYLIST")]
    Playlist(Playlist),
    #[serde(rename = "FOLDER")]
    Folder(Folder),
}

impl PlaylistItem {
    #[inline]
    pub fn id(&self) -> &str {
        match self {
            Self::Playlist(p) => &p.uuid,
            Self::Folder(f) => &f.id,
        }
    }

    #[inline]
    pub fn title(&self) -> &str {
        match self {
            Self::Playlist(p) => &p.title,
            Self::Folder(f) => &f.name,
        }
    }

    #[inline]
    pub fn is_folder(&self) -> bool {
        matches!(self, Self::Folder(_))
    }

    #[inline]
    pub fn as_playlist(&self) -> Option<&Playlist> {
        match self {
            Self::Playlist(p) => Some(p),
            Self::Folder(_) => None,
        }
    }

    #[inline]
    pub fn as_folder(&self) -> Option<&Folder> {
        match self {
            Self::Folder(f) => Some(f),
            Self::Playlist(_) => None,
        }
    }

    pub fn created_timestamp(&self) -> Option<&str> {
        match self {
            Self::Playlist(p) => p.created.as_deref(),
            Self::Folder(f) => f.created_at.as_deref(),
        }
    }

    pub fn updated_timestamp(&self) -> Option<&str> {
        match self {
            Self::Playlist(p) => p.last_updated.as_deref(),
            Self::Folder(f) => f.last_modified_at.as_deref(),
        }
    }
}

/// Raw wrapper for items returned by `/v2/my-collection/playlists/folders`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawFolderOrPlaylistItem {
    pub item_type: String,
    pub data: serde_json::Value,
}

impl RawFolderOrPlaylistItem {
    pub fn into_playlist_item(self) -> Result<PlaylistItem, serde_json::Error> {
        if self.item_type == "FOLDER" {
            let folder: Folder = serde_json::from_value(self.data)?;
            Ok(PlaylistItem::Folder(folder))
        } else {
            let playlist: Playlist = serde_json::from_value(self.data)?;
            Ok(PlaylistItem::Playlist(playlist))
        }
    }
}

/// Response payload from `/v2/my-collection/playlists/folders`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderCollectionResponse {
    pub items: Vec<RawFolderOrPlaylistItem>,
    pub total_number_of_items: u64,
    pub cursor: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_playlist_and_folder_deserialization() {
        let json = r#"{
            "items": [
                {
                    "itemType": "FOLDER",
                    "data": {
                        "id": "folder-123",
                        "name": "My Rock Folder",
                        "totalNumberOfItems": 4,
                        "createdAt": "2025-01-10T12:00:00Z",
                        "lastModifiedAt": "2025-01-15T12:00:00Z"
                    }
                },
                {
                    "itemType": "PLAYLIST",
                    "data": {
                        "uuid": "playlist-456",
                        "title": "Favorite Jams",
                        "description": "Great hits",
                        "creator": { "id": 99, "name": "Azula" },
                        "numberOfTracks": 42,
                        "duration": 7200,
                        "squareImage": "hash-1234",
                        "created": "2025-02-01T12:00:00Z",
                        "lastUpdated": "2025-02-05T12:00:00Z"
                    }
                }
            ],
            "totalNumberOfItems": 2,
            "cursor": "cursor-token-abc"
        }"#;

        let resp: FolderCollectionResponse = serde_json::from_str(json).unwrap();
        assert_eq!(resp.total_number_of_items, 2);
        assert_eq!(resp.cursor.as_deref(), Some("cursor-token-abc"));

        let mut items = Vec::new();
        for raw in resp.items {
            items.push(raw.into_playlist_item().unwrap());
        }

        assert_eq!(items.len(), 2);
        assert!(items[0].is_folder());
        assert_eq!(items[0].id(), "folder-123");
        assert_eq!(items[0].title(), "My Rock Folder");

        assert!(!items[1].is_folder());
        let playlist = items[1].as_playlist().unwrap();
        assert_eq!(playlist.uuid, "playlist-456");
        assert_eq!(playlist.creator_name(), "Azula");
        assert_eq!(
            playlist.cover_url(320).as_deref(),
            Some("https://resources.tidal.com/images/hash/1234/320x320.jpg")
        );
    }
}
