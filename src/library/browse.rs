#![allow(dead_code, clippy::collapsible_if, clippy::ptr_arg)]
//! Library browsing logic (pure, no Ratatui dependency).
//!
//! Provides [`LibraryBrowser`]: selection, scrolling, filtering, sorting and
//! section/item resolution for the four library views (All Tracks, Artists,
//! Albums, Folders). All logic operates on an immutable [`Library`] snapshot,
//! making it straightforward to unit test without a terminal or audio device.

use std::collections::HashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::library::model::{AlbumId, ArtistId, Library, LibraryTrack, TrackId};

/// The four library sections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibrarySection {
    #[default]
    AllTracks,
    Artists,
    Albums,
    Folders,
}

/// Available sort fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Title,
    Artist,
    Album,
    Duration,
    DateAdded,
    Path,
    Name,
}

/// Contextual filter applied to the track list when drilled into an entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryContext {
    Artist(ArtistId),
    Album(AlbumId),
    Folder(PathBuf),
}

/// A single selectable row within a library view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionItem {
    Track { index: usize },
    Artist(ArtistId),
    Album(AlbumId),
    Folder(PathBuf),
}

/// Stateful browser over a library snapshot.
///
/// The browser owns only UI-suitable state (selection, scroll, filter, sort).
/// It does not own the library data or the audio queue.
#[derive(Clone, Debug)]
pub struct LibraryBrowser {
    pub view: LibrarySection,
    pub context: Option<LibraryContext>,
    pub selection: usize,
    pub scroll: usize,
    pub filter: String,
    pub sort: SortBy,
    pub filter_focused: bool,
}

impl Default for LibraryBrowser {
    fn default() -> Self {
        Self {
            view: LibrarySection::default(),
            context: None,
            selection: 0,
            scroll: 0,
            filter: String::new(),
            sort: SortBy::default(),
            filter_focused: true,
        }
    }
}

impl LibraryBrowser {
    /// Constructs a browser showing the All Tracks section.
    pub fn new() -> Self {
        Self::default()
    }

    /// Switch to a section, clearing any drilled-in context.
    pub fn set_section(&mut self, view: LibrarySection) {
        self.view = view;
        self.context = None;
        self.selection = 0;
        self.scroll = 0;
        self.filter.clear();
    }

    /// Drill into an entity context.
    pub fn enter_context(&mut self, context: LibraryContext) {
        self.context = Some(context);
        self.selection = 0;
        self.scroll = 0;
        self.filter.clear();
    }

    /// Leave the current drilled-in context, if any.
    pub fn leave_context(&mut self) -> bool {
        if self.context.take().is_some() {
            self.selection = 0;
            self.scroll = 0;
            self.filter.clear();
            true
        } else {
            false
        }
    }

    /// Returns the currently selected `SectionItem`, if any.
    pub fn selected_section_item(&self, library: &Library) -> Option<SectionItem> {
        let items = self.section_items(library);
        items.get(self.selection_for(library)).cloned()
    }

    /// Returns the items rendered for the current view/context, after
    /// filtering and sorting.
    pub fn section_items(&self, library: &Library) -> Vec<SectionItem> {
        let mut items: Vec<SectionItem> = Vec::new();

        match self.view {
            LibrarySection::AllTracks => {
                for (i, track) in library.tracks.iter().enumerate() {
                    if self.track_matches_context(track) {
                        items.push(SectionItem::Track { index: i });
                    }
                }
            }
            LibrarySection::Artists => {
                if self.context.is_some() {
                    // Drilled into an entity: list its tracks.
                    for (i, track) in library.tracks.iter().enumerate() {
                        if self.track_matches_context(track) {
                            items.push(SectionItem::Track { index: i });
                        }
                    }
                } else {
                    let mut seen: HashSet<ArtistId> = HashSet::new();
                    for track in &library.tracks {
                        for aid in &track.artist_ids {
                            if seen.insert(*aid) {
                                items.push(SectionItem::Artist(*aid));
                            }
                        }
                    }
                }
            }
            LibrarySection::Albums => {
                if self.context.is_some() {
                    for (i, track) in library.tracks.iter().enumerate() {
                        if self.track_matches_context(track) {
                            items.push(SectionItem::Track { index: i });
                        }
                    }
                } else {
                    let mut seen: HashSet<AlbumId> = HashSet::new();
                    for track in &library.tracks {
                        if let Some(aid) = track.album_id {
                            if seen.insert(aid) {
                                items.push(SectionItem::Album(aid));
                            }
                        }
                    }
                }
            }
            LibrarySection::Folders => {
                if self.context.is_some() {
                    for (i, track) in library.tracks.iter().enumerate() {
                        if self.track_matches_context(track) {
                            items.push(SectionItem::Track { index: i });
                        }
                    }
                } else {
                    let mut folder_map: HashMap<PathBuf, Vec<usize>> = HashMap::new();
                    for (i, track) in library.tracks.iter().enumerate() {
                        let folder = self.longest_matching_folder(track, library);
                        folder_map.entry(folder).or_default().push(i);
                    }
                    for folder in folder_map.keys() {
                        items.push(SectionItem::Folder(folder.clone()));
                    }
                }
            }
        }

        self.sort_items(library, &mut items);
        self.apply_filter(library, &mut items);
        items
    }

    /// Primary display text for an item.
    pub fn item_primary_text(&self, item: &SectionItem, library: &Library) -> String {
        match item {
            SectionItem::Track { index } => {
                if let Some(track) = library.tracks.get(*index) {
                    track.title.clone().unwrap_or_else(|| {
                        track
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("No Title")
                            .to_string()
                    })
                } else {
                    "No Title".to_string()
                }
            }
            SectionItem::Artist(aid) => library
                .artists
                .iter()
                .find(|a| a.id == *aid)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "Unknown Artist".to_string()),
            SectionItem::Album(aid) => library
                .albums
                .iter()
                .find(|a| a.id == *aid)
                .map(|a| a.title.clone())
                .unwrap_or_else(|| "Unknown Album".to_string()),
            SectionItem::Folder(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string()),
        }
    }

    /// Secondary (sub-title) display text for an item.
    pub fn item_secondary_text(&self, item: &SectionItem, library: &Library) -> String {
        match item {
            SectionItem::Track { index } => {
                if let Some(track) = library.tracks.get(*index) {
                    let artists = self.artist_names(library, &track.artist_ids);
                    if artists.is_empty() {
                        "Unknown Artist".to_string()
                    } else {
                        artists
                    }
                } else {
                    "Unknown Artist".to_string()
                }
            }
            SectionItem::Artist(aid) => {
                let count = self.track_count_for_context(library, &LibraryContext::Artist(*aid));
                format!("{} track{}", count, if count == 1 { "" } else { "s" })
            }
            SectionItem::Album(aid) => {
                let count = self.track_count_for_context(library, &LibraryContext::Album(*aid));
                let artist = library
                    .albums
                    .iter()
                    .find(|a| a.id == *aid)
                    .and_then(|a| a.artist_id)
                    .and_then(|aid| {
                        library
                            .artists
                            .iter()
                            .find(|a| a.id == aid)
                            .map(|a| a.name.as_str())
                    })
                    .unwrap_or("Unknown Artist");
                format!(
                    "{} • {} track{}",
                    artist,
                    count,
                    if count == 1 { "" } else { "s" }
                )
            }
            SectionItem::Folder(path) => {
                let count =
                    self.track_count_for_context(library, &LibraryContext::Folder(path.clone()));
                format!("{} track{}", count, if count == 1 { "" } else { "s" })
            }
        }
    }

    /// Returns the currently selected item, if any.
    pub fn selected_item<'a>(&self, items: &'a [SectionItem]) -> Option<&'a SectionItem> {
        if items.is_empty() {
            None
        } else {
            items.get(self.selection.min(items.len() - 1))
        }
    }

    /// Moves selection to the next row, clamped to the last row.
    pub fn select_next(&mut self, len: usize) {
        if len == 0 {
            self.selection = 0;
            return;
        }
        let last = len - 1;
        self.selection = self.selection.saturating_add(1).min(last);
        self.scroll_to_selection(len);
    }

    /// Moves selection to the previous row, clamped to the first row.
    pub fn select_previous(&mut self) {
        self.selection = self.selection.saturating_sub(1);
        if self.selection < self.scroll {
            self.scroll = self.selection;
        }
    }

    /// Ensures the selected row is within the visible scroll window.
    pub fn scroll_to_selection(&mut self, len: usize) {
        if len == 0 {
            self.selection = 0;
            self.scroll = 0;
            return;
        }
        let last = len - 1;
        self.selection = self.selection.min(last);
        // Keep a window of 20 rows; adjust scroll so selection stays visible.
        let window = 20usize;
        if self.selection < self.scroll {
            self.scroll = self.selection;
        } else if self.selection >= self.scroll.saturating_add(window) {
            self.scroll = self.selection.saturating_sub(window - 1);
        }
    }

    /// Toggles filter input focus.
    pub fn toggle_filter_focus(&mut self) {
        self.filter_focused = !self.filter_focused;
        if !self.filter_focused {
            self.filter.clear();
        }
    }

    /// Appends a character to the filter text.
    pub fn filter_push_char(&mut self, c: char) {
        self.filter.push(c);
        self.selection = 0;
        self.scroll = 0;
    }

    /// Removes the last character from the filter text.
    pub fn filter_backspace(&mut self) {
        self.filter.pop();
        self.selection = 0;
        self.scroll = 0;
    }

    /// Cycles the sort field.
    pub fn cycle_sort(&mut self) {
        self.sort = match self.sort {
            SortBy::Title => SortBy::Artist,
            SortBy::Artist => SortBy::Album,
            SortBy::Album => SortBy::Duration,
            SortBy::Duration => SortBy::DateAdded,
            SortBy::DateAdded => SortBy::Path,
            SortBy::Path => SortBy::Name,
            SortBy::Name => SortBy::Title,
        };
        self.selection = 0;
        self.scroll = 0;
    }

    /// Returns `true` when `track` matches the current context filter.
    fn track_matches_context(&self, track: &LibraryTrack) -> bool {
        match &self.context {
            None => true,
            Some(LibraryContext::Artist(aid)) => track.artist_ids.contains(aid),
            Some(LibraryContext::Album(aid)) => track.album_id == Some(*aid),
            Some(LibraryContext::Folder(path)) => track.path.starts_with(path),
        }
    }

    /// Longest configured folder that is a prefix of the track's path.
    fn longest_matching_folder<'a>(&self, track: &LibraryTrack, library: &'a Library) -> PathBuf {
        let mut best: Option<&'a PathBuf> = None;
        for folder in &library.folders {
            if track.path.starts_with(folder) {
                match &best {
                    None => best = Some(folder),
                    Some(b) if folder.as_os_str().len() > b.as_os_str().len() => {
                        best = Some(folder)
                    }
                    _ => {}
                }
            }
        }
        best.cloned()
            .unwrap_or_else(|| track.path.parent().unwrap_or(Path::new("")).to_path_buf())
    }

    /// Counts tracks matching a context filter.
    fn track_count_for_context(&self, library: &Library, context: &LibraryContext) -> usize {
        match context {
            LibraryContext::Artist(aid) => library
                .tracks
                .iter()
                .filter(|t| t.artist_ids.contains(aid))
                .count(),
            LibraryContext::Album(aid) => library
                .tracks
                .iter()
                .filter(|t| t.album_id == Some(*aid))
                .count(),
            LibraryContext::Folder(path) => library
                .tracks
                .iter()
                .filter(|t| t.path.starts_with(path))
                .count(),
        }
    }

    /// Sorts items in place according to `self.sort`.
    fn sort_items(&self, library: &Library, items: &mut Vec<SectionItem>) {
        let is_entity = !self.context.is_some()
            && matches!(
                self.view,
                LibrarySection::Artists | LibrarySection::Albums | LibrarySection::Folders
            );
        if is_entity {
            items.sort_by(|a, b| {
                self.item_primary_text(a, library)
                    .to_lowercase()
                    .cmp(&self.item_primary_text(b, library).to_lowercase())
                    .then_with(|| {
                        self.item_secondary_text(a, library)
                            .cmp(&self.item_secondary_text(b, library))
                    })
            });
            return;
        }
        match self.sort {
            SortBy::Title => items.sort_by(|a, b| {
                self.track_title(library, a)
                    .cmp(&self.track_title(library, b))
            }),
            SortBy::Artist => items.sort_by(|a, b| {
                self.track_artists(library, a)
                    .cmp(&self.track_artists(library, b))
            }),
            SortBy::Album => items.sort_by(|a, b| {
                self.track_album(library, a)
                    .cmp(&self.track_album(library, b))
            }),
            SortBy::Duration => items.sort_by(|a, b| {
                self.track_duration(library, a)
                    .cmp(&self.track_duration(library, b))
            }),
            SortBy::DateAdded => items.sort_by(|a, b| {
                self.track_date_added(library, a)
                    .cmp(&self.track_date_added(library, b))
            }),
            SortBy::Path => items.sort_by(|a, b| {
                self.track_path(library, a)
                    .cmp(&self.track_path(library, b))
            }),
            SortBy::Name => items.sort_by(|a, b| {
                self.item_primary_text(a, library)
                    .to_lowercase()
                    .cmp(&self.item_primary_text(b, library).to_lowercase())
                    .then_with(|| {
                        self.item_secondary_text(a, library)
                            .cmp(&self.item_secondary_text(b, library))
                    })
            }),
        }
    }

    fn track_path(&self, library: &Library, item: &SectionItem) -> String {
        match item {
            SectionItem::Track { index } => library
                .tracks
                .get(*index)
                .map(|t| t.path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Effective selection index after filtering, preserving the selected
    /// track when it remains visible.
    pub fn selection_for(&self, library: &Library) -> usize {
        if self.filter.is_empty() {
            return self.selection;
        }
        let items = self.section_items(library);
        let selected_id = self.selected_track_id(library, &items);
        if let Some(id) = selected_id {
            if let Some(pos) = items.iter().position(|it| {
                matches!(it, SectionItem::Track { index } if library.tracks.get(*index).is_some_and(|t| t.id == id))
            }) {
                return pos;
            }
        }
        self.selection.min(items.len().saturating_sub(1))
    }

    /// Track id currently selected, if the selected item is a track.
    pub fn selected_track_id(&self, library: &Library, items: &[SectionItem]) -> Option<TrackId> {
        let item = items.get(self.selection)?;
        match item {
            SectionItem::Track { index } => library.tracks.get(*index).map(|t| t.id),
            _ => None,
        }
    }

    /// Keeps only items whose text contains the filter (case-insensitive).
    fn apply_filter(&self, library: &Library, items: &mut Vec<SectionItem>) -> usize {
        if self.filter.is_empty() {
            return self.selection.min(items.len().saturating_sub(1));
        }
        let f = self.filter.to_lowercase();
        let selected_id = self.selected_track_id(library, items);
        items.retain(|item| {
            let primary = self.item_primary_text(item, library).to_lowercase();
            let secondary = self.item_secondary_text(item, library).to_lowercase();
            primary.contains(&f) || secondary.contains(&f)
        });
        let best = if let Some(id) = selected_id {
            items.iter().position(|it| {
                matches!(it, SectionItem::Track { index } if library.tracks.get(*index).is_some_and(|t| t.id == id))
            })
        } else {
            None
        };
        best.unwrap_or_else(|| self.selection.min(items.len().saturating_sub(1)))
    }

    /// Lower-cased title sort key for a track item; empty for non-track items.
    fn track_title(&self, library: &Library, item: &SectionItem) -> String {
        match item {
            SectionItem::Track { index } => library
                .tracks
                .get(*index)
                .and_then(|t| t.title.as_deref())
                .unwrap_or("")
                .to_lowercase(),
            _ => String::new(),
        }
    }

    /// Lower-cased artist sort key for a track item.
    fn track_artists(&self, library: &Library, item: &SectionItem) -> String {
        match item {
            SectionItem::Track { index } => library
                .tracks
                .get(*index)
                .map(|t| self.artist_names(library, &t.artist_ids))
                .unwrap_or_default()
                .to_lowercase(),
            _ => String::new(),
        }
    }

    /// Lower-cased album sort key for a track item.
    fn track_album(&self, library: &Library, item: &SectionItem) -> String {
        match item {
            SectionItem::Track { index } => library
                .tracks
                .get(*index)
                .and_then(|t| t.album_id)
                .and_then(|aid| {
                    library
                        .albums
                        .iter()
                        .find(|a| a.id == aid)
                        .map(|a| a.title.as_str())
                })
                .unwrap_or("")
                .to_lowercase(),
            _ => String::new(),
        }
    }

    /// Duration sort key for a track item.
    fn track_duration(&self, library: &Library, item: &SectionItem) -> std::time::Duration {
        match item {
            SectionItem::Track { index } => library
                .tracks
                .get(*index)
                .and_then(|t| t.duration)
                .unwrap_or_default(),
            _ => std::time::Duration::ZERO,
        }
    }

    /// Date added sort key for a track item.
    fn track_date_added(&self, library: &Library, item: &SectionItem) -> std::time::SystemTime {
        match item {
            SectionItem::Track { index } => library
                .tracks
                .get(*index)
                .map(|t| t.date_added)
                .unwrap_or(std::time::UNIX_EPOCH),
            _ => std::time::UNIX_EPOCH,
        }
    }

    /// Joins artist names for a track with ", ".
    pub fn artist_names(&self, library: &Library, artist_ids: &[ArtistId]) -> String {
        if artist_ids.is_empty() {
            return String::new();
        }
        let names: Vec<String> = artist_ids
            .iter()
            .filter_map(|aid| {
                library
                    .artists
                    .iter()
                    .find(|a| a.id == *aid)
                    .map(|a| a.name.clone())
            })
            .collect();
        if names.is_empty() {
            String::new()
        } else {
            names.join(", ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::model::{Album, Artist, Library, LibraryTrack, TrackId};
    use std::time::UNIX_EPOCH;

    fn lib_track(
        id: u64,
        path: &str,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
    ) -> LibraryTrack {
        let mut artist_ids = Vec::new();
        if let Some(a) = artist {
            artist_ids.push(ArtistId(hash_string(a)));
        }
        LibraryTrack {
            id: TrackId(id),
            path: PathBuf::from(path),
            title: Some(title.to_string()),
            artist_ids,
            album_id: album.map(|_| AlbumId(hash_string(album.unwrap_or("")))),
            duration: None,
            track_number: None,
            disc_number: None,
            date_added: UNIX_EPOCH,
            file_mtime: None,
            file_size: None,
        }
    }

    fn hash_string(s: &str) -> u64 {
        let mut h: u64 = 0;
        for b in s.bytes() {
            h = h.wrapping_mul(31).wrapping_add(b as u64);
        }
        if h == 0 { 1 } else { h }
    }

    fn library() -> Library {
        Library {
            tracks: vec![
                lib_track(
                    1,
                    "/Music/A/one.mp3",
                    "One Track",
                    Some("Artist A"),
                    Some("Album X"),
                ),
                lib_track(
                    2,
                    "/Music/B/two.mp3",
                    "Two Track",
                    Some("Artist B"),
                    Some("Album Y"),
                ),
                lib_track(
                    3,
                    "/Music/A/three.mp3",
                    "Three Track",
                    Some("Artist A"),
                    Some("Album X"),
                ),
                lib_track(4, "/Music/C/four.mp3", "Four Track", Some("Artist C"), None),
            ],
            artists: vec![
                Artist {
                    id: ArtistId(hash_string("Artist A")),
                    name: "Artist A".to_string(),
                },
                Artist {
                    id: ArtistId(hash_string("Artist B")),
                    name: "Artist B".to_string(),
                },
                Artist {
                    id: ArtistId(hash_string("Artist C")),
                    name: "Artist C".to_string(),
                },
            ],
            albums: vec![
                Album {
                    id: AlbumId(hash_string("Album X")),
                    title: "Album X".to_string(),
                    artist_id: Some(ArtistId(hash_string("Artist A"))),
                    year: None,
                    artwork_path: None,
                },
                Album {
                    id: AlbumId(hash_string("Album Y")),
                    title: "Album Y".to_string(),
                    artist_id: Some(ArtistId(hash_string("Artist B"))),
                    year: None,
                    artwork_path: None,
                },
            ],
            folders: vec![
                PathBuf::from("/Music/A"),
                PathBuf::from("/Music/B"),
                PathBuf::from("/Music/C"),
            ],
            version: 1,
        }
    }

    #[test]
    fn all_tracks_section_returns_all_tracks() {
        let browser = LibraryBrowser::new();
        let lib = library();
        let items = browser.section_items(&lib);
        assert_eq!(items.len(), 4);
        assert!(matches!(items[0], SectionItem::Track { index: _ }));
    }

    #[test]
    fn artists_section_returns_unique_artists() {
        let browser = LibraryBrowser {
            view: LibrarySection::Artists,
            ..Default::default()
        };
        let lib = library();
        let items = browser.section_items(&lib);
        assert_eq!(items.len(), 3);
        assert!(items.iter().all(|i| matches!(i, SectionItem::Artist(_))));
    }

    #[test]
    fn albums_section_returns_unique_albums() {
        let browser = LibraryBrowser {
            view: LibrarySection::Albums,
            ..Default::default()
        };
        let lib = library();
        let items = browser.section_items(&lib);
        // 3 tracks have albums (one has None)
        let album_count = items
            .iter()
            .filter(|i| matches!(i, SectionItem::Album(_)))
            .count();
        assert_eq!(album_count, 2);
    }

    #[test]
    fn folders_section_groups_by_folder() {
        let browser = LibraryBrowser {
            view: LibrarySection::Folders,
            ..Default::default()
        };
        let lib = library();
        let items = browser.section_items(&lib);
        assert_eq!(items.len(), 3);
        assert!(items.iter().all(|i| matches!(i, SectionItem::Folder(_))));
    }

    #[test]
    fn artist_context_filters_tracks() {
        let aid = ArtistId(hash_string("Artist A"));
        let browser = LibraryBrowser {
            view: LibrarySection::AllTracks,
            context: Some(LibraryContext::Artist(aid)),
            ..Default::default()
        };
        let lib = library();
        let items = browser.section_items(&lib);
        assert_eq!(items.len(), 2); // One Track and Three Track
    }

    #[test]
    fn album_context_filters_tracks() {
        let aid = AlbumId(hash_string("Album X"));
        let browser = LibraryBrowser {
            view: LibrarySection::AllTracks,
            context: Some(LibraryContext::Album(aid)),
            ..Default::default()
        };
        let lib = library();
        let items = browser.section_items(&lib);
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn select_next_clamps_to_last() {
        let mut browser = LibraryBrowser::new();
        browser.select_next(4);
        assert_eq!(browser.selection, 1);
        browser.select_next(4);
        browser.select_next(4);
        browser.select_next(4);
        assert_eq!(browser.selection, 3);
        browser.select_next(4);
        assert_eq!(browser.selection, 3);
    }

    #[test]
    fn select_previous_clamps_to_first() {
        let mut browser = LibraryBrowser::new();
        browser.selection = 3;
        browser.select_previous();
        assert_eq!(browser.selection, 2);
        browser.select_previous();
        browser.select_previous();
        browser.select_previous();
        browser.select_previous();
        assert_eq!(browser.selection, 0);
    }

    #[test]
    fn filter_matches_title_case_insensitive() {
        let mut browser = LibraryBrowser::new();
        browser.filter_push_char('o');
        browser.filter_push_char('n');
        let lib = library();
        let items = browser.section_items(&lib);
        // "One Track" contains "on"; "Two Track" contains no "on"; "Three Track" contains no "on" (well, "Three" no)
        // Actually "on" matches "One Track" only
        assert_eq!(items.len(), 1);
        if let SectionItem::Track { index } = items[0] {
            assert_eq!(index, 0);
        } else {
            panic!("expected track item");
        }
    }

    #[test]
    fn filter_clears_on_unfocus() {
        let mut browser = LibraryBrowser::new();
        browser.filter_push_char('o');
        assert!(!browser.filter.is_empty());
        browser.toggle_filter_focus();
        assert!(browser.filter.is_empty());
    }

    #[test]
    fn cycle_sort_changes_field() {
        let mut browser = LibraryBrowser::new();
        assert_eq!(browser.sort, SortBy::Title);
        browser.cycle_sort();
        assert_eq!(browser.sort, SortBy::Artist);
        browser.cycle_sort();
        assert_eq!(browser.sort, SortBy::Album);
    }

    #[test]
    fn empty_library_returns_no_items() {
        let browser = LibraryBrowser::new();
        let lib = Library::default();
        let items = browser.section_items(&lib);
        assert!(items.is_empty());
        assert_eq!(browser.selected_item(&items), None);
    }

    #[test]
    fn scroll_to_selection_keeps_visible() {
        let mut browser = LibraryBrowser::new();
        for _ in 0..25 {
            browser.select_next(30);
        }
        assert!(browser.selection >= browser.scroll);
        assert!(browser.selection < browser.scroll.saturating_add(20));
    }

    #[test]
    fn artist_names_joins_with_comma() {
        let browser = LibraryBrowser::new();
        let lib = library();
        // Track 1 has Artist A only
        let names = browser.artist_names(&lib, &[ArtistId(hash_string("Artist A"))]);
        assert_eq!(names, "Artist A");
        let empty = browser.artist_names(&lib, &[]);
        assert!(empty.is_empty());
    }

    #[test]
    fn sort_by_path_and_name() {
        let mut browser = LibraryBrowser::new();
        browser.sort = SortBy::Path;
        let items = browser.section_items(&library());
        let paths: Vec<String> = items
            .iter()
            .map(|i| {
                if let SectionItem::Track { index } = i {
                    library().tracks[*index].path.to_string_lossy().into_owned()
                } else {
                    String::new()
                }
            })
            .collect();
        let mut sorted = paths.clone();
        sorted.sort();
        assert_eq!(paths, sorted);

        browser.sort = SortBy::Name;
        browser.view = LibrarySection::Artists;
        browser.context = None;
        let items = browser.section_items(&library());
        let names: Vec<String> = items
            .iter()
            .map(|i| browser.item_primary_text(i, &library()).to_lowercase())
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
    }

    #[test]
    fn folders_section_sorts_alphabetically() {
        let browser = LibraryBrowser {
            view: LibrarySection::Folders,
            ..Default::default()
        };
        let lib = library();
        let items = browser.section_items(&lib);
        let names: Vec<String> = items
            .iter()
            .map(|i| browser.item_primary_text(i, &lib).to_lowercase())
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
    }

    #[test]
    fn filter_preserves_selected_track_when_visible() {
        let mut browser = LibraryBrowser::new();
        let lib = library();
        browser.selection = 1;
        browser.filter = "three".to_string();
        let items = browser.section_items(&lib);
        let selected = browser.selected_section_item(&lib);
        assert_eq!(selected, items.get(browser.selection_for(&lib)).cloned());
        assert!(
            matches!(selected, Some(SectionItem::Track { index }) if lib.tracks[index].title.as_deref() == Some("Three Track"))
        );
    }

    #[test]
    fn empty_filter_returns_full_list() {
        let mut browser = LibraryBrowser::new();
        browser.filter = "zzz".to_string();
        assert!(browser.section_items(&library()).is_empty());
        browser.filter.clear();
        assert_eq!(browser.section_items(&library()).len(), 4);
    }

    #[test]
    fn item_primary_and_secondary_text() {
        let browser = LibraryBrowser::new();
        let lib = library();
        let items = browser.section_items(&lib);
        let first = &items[0];
        let primary = browser.item_primary_text(first, &lib);
        let secondary = browser.item_secondary_text(first, &lib);
        assert!(!primary.is_empty());
        assert!(!secondary.is_empty());
    }
}
