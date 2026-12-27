#![allow(dead_code)]

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TrackId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArtistId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AlbumId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryTrack {
    pub id: TrackId,
    pub path: PathBuf,
    pub title: Option<String>,
    pub artist_ids: Vec<ArtistId>,
    pub album_id: Option<AlbumId>,
    pub duration: Option<Duration>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub date_added: SystemTime,
    pub file_mtime: Option<SystemTime>,
    pub file_size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artist {
    pub id: ArtistId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Album {
    pub id: AlbumId,
    pub title: String,
    pub artist_id: Option<ArtistId>,
    pub year: Option<u32>,
    pub artwork_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub tracks: Vec<LibraryTrack>,
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub folders: Vec<PathBuf>,
    pub version: u32,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            artists: Vec::new(),
            albums: Vec::new(),
            folders: Vec::new(),
            version: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibrarySource {
    pub path: PathBuf,
    pub recursive: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_library_is_empty() {
        let lib = Library::default();
        assert!(lib.tracks.is_empty());
        assert!(lib.artists.is_empty());
        assert!(lib.albums.is_empty());
        assert_eq!(lib.version, 1);
    }

    #[test]
    fn track_equality() {
        let t = LibraryTrack {
            id: TrackId(1),
            path: PathBuf::from("/a.mp3"),
            title: Some("t".into()),
            artist_ids: vec![],
            album_id: None,
            duration: None,
            track_number: None,
            disc_number: None,
            date_added: SystemTime::UNIX_EPOCH,
            file_mtime: None,
            file_size: None,
        };
        assert_eq!(t, t.clone());
    }

    #[test]
    fn missing_metadata_allowed() {
        let t = LibraryTrack {
            id: TrackId(2),
            path: PathBuf::from("/b.flac"),
            title: None,
            artist_ids: vec![],
            album_id: None,
            duration: None,
            track_number: None,
            disc_number: None,
            date_added: SystemTime::UNIX_EPOCH,
            file_mtime: None,
            file_size: None,
        };
        assert!(t.title.is_none());
        assert!(t.track_number.is_none());
        assert!(t.disc_number.is_none());
    }

    #[test]
    fn track_and_disc_numbers_are_optional() {
        let t = LibraryTrack {
            id: TrackId(3),
            path: PathBuf::from("/c.mp3"),
            title: Some("c".into()),
            artist_ids: vec![],
            album_id: None,
            duration: None,
            track_number: Some(4),
            disc_number: Some(2),
            date_added: SystemTime::UNIX_EPOCH,
            file_mtime: None,
            file_size: None,
        };
        assert_eq!(t.track_number, Some(4));
        assert_eq!(t.disc_number, Some(2));
    }
}
