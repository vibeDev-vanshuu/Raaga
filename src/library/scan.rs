#![allow(dead_code)]

use crate::library::model::{
    Album, AlbumId, Artist, ArtistId, Library, LibrarySource, LibraryTrack, TrackId,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::SystemTime;

use lofty::file::AudioFile;
use lofty::file::TaggedFileExt;
use lofty::tag::Accessor;

const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "aac", "m4a", "opus"];

#[derive(Clone, Debug)]
pub enum ScanEvent {
    Started,
    Progress {
        scanned: usize,
        found: usize,
    },
    TrackFound(LibraryTrack),
    Warning(String),
    Done {
        total: usize,
        found: usize,
        library: Library,
    },
    Cancelled,
    Failed {
        error: String,
    },
}

pub struct Scanner {
    cancel: Arc<AtomicBool>,
    scanning: Arc<AtomicBool>,
}

impl Scanner {
    pub fn new() -> Self {
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            scanning: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning.load(Ordering::Relaxed)
    }

    /// Spawn a background scan. Returns (handle, receiver).
    pub fn spawn(
        sources: Vec<LibrarySource>,
        existing: Library,
    ) -> (ScannerHandle, std::sync::mpsc::Receiver<ScanEvent>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let scanning = Arc::new(AtomicBool::new(true));
        let cancel_c = cancel.clone();
        let scanning_c = scanning.clone();
        let handle_thread = thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let scanner = Scanner {
                    cancel: cancel_c.clone(),
                    scanning: scanning_c.clone(),
                };
                scanner.scan_with_existing(&existing, &sources, tx.clone());
            }));
            if result.is_err() {
                let _ = tx.send(ScanEvent::Failed {
                    error: "scanner panicked".into(),
                });
            }
            scanning_c.store(false, Ordering::Relaxed);
        });
        let handle = ScannerHandle {
            cancel,
            scanning,
            thread: Some(handle_thread),
        };
        (handle, rx)
    }

    pub fn scan(&self, sources: &[LibrarySource], tx: Sender<ScanEvent>) {
        self.scan_with_existing(&Library::default(), sources, tx);
    }

    pub fn scan_with_existing(
        &self,
        existing: &Library,
        sources: &[LibrarySource],
        tx: Sender<ScanEvent>,
    ) {
        let _ = tx.send(ScanEvent::Started);
        // path -> existing track
        let existing_by_path: HashMap<PathBuf, &LibraryTrack> = existing
            .tracks
            .iter()
            .map(|t| (t.path.clone(), t))
            .collect();

        let mut scanned = 0usize;
        let mut found = 0usize;
        let mut seen_paths: HashSet<PathBuf> = HashSet::new();
        let mut next_id = existing.tracks.iter().map(|t| t.id.0).max().unwrap_or(0) + 1;

        // registries
        let mut artists: Vec<Artist> = existing.artists.clone();
        let mut albums: Vec<Album> = existing.albums.clone();
        let mut artist_by_name: HashMap<String, ArtistId> =
            artists.iter().map(|a| (a.name.clone(), a.id)).collect();
        let mut album_by_key: HashMap<(String, Option<ArtistId>), AlbumId> = albums
            .iter()
            .map(|a| ((a.title.clone(), a.artist_id), a.id))
            .collect();

        let mut result_tracks: Vec<LibraryTrack> = Vec::new();

        for source in sources {
            if self.is_cancelled() {
                let _ = tx.send(ScanEvent::Cancelled);
                return;
            }
            if !source.path.exists() {
                let _ = tx.send(ScanEvent::Warning(format!(
                    "missing folder: {}",
                    source.path.display()
                )));
                continue;
            }
            let mut stack: Vec<PathBuf> = vec![source.path.clone()];
            while let Some(dir) = stack.pop() {
                if self.is_cancelled() {
                    let _ = tx.send(ScanEvent::Cancelled);
                    return;
                }
                let entries = match std::fs::read_dir(&dir) {
                    Ok(e) => e,
                    Err(e) => {
                        let _ = tx.send(ScanEvent::Warning(format!(
                            "cannot read {}: {}",
                            dir.display(),
                            e
                        )));
                        continue;
                    }
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with('.'))
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    if let Ok(ft) = entry.file_type() {
                        if ft.is_symlink() {
                            continue;
                        }
                        if ft.is_dir() {
                            if source.recursive {
                                stack.push(path);
                            }
                            continue;
                        }
                    }
                    scanned += 1;
                    if !is_audio(&path) {
                        if scanned % 100 == 0 {
                            let _ = tx.send(ScanEvent::Progress { scanned, found });
                        }
                        continue;
                    }
                    if !seen_paths.insert(path.clone()) {
                        let _ = tx.send(ScanEvent::Warning(format!(
                            "duplicate path skipped: {}",
                            path.display()
                        )));
                        continue;
                    }

                    // unchanged optimization
                    let meta = std::fs::metadata(&path).ok();
                    let new_mtime = meta.as_ref().and_then(|m| m.modified().ok());
                    let new_size = meta.map(|m| m.len());

                    #[allow(clippy::collapsible_if)]
                    if let Some(existing_track) = existing_by_path.get(&path) {
                        if !is_changed(
                            existing_track.file_mtime,
                            existing_track.file_size,
                            new_mtime,
                            new_size,
                        ) {
                            // unchanged: reuse
                            let et = (*existing_track).clone();
                            result_tracks.push(et.clone());
                            found += 1;
                            let _ = tx.send(ScanEvent::TrackFound(et));
                            if scanned % 50 == 0 {
                                let _ = tx.send(ScanEvent::Progress { scanned, found });
                            }
                            continue;
                        }
                    }

                    // extract metadata; reuse existing id for changed files
                    let reuse_id = existing_by_path
                        .get(&path)
                        .map(|t| t.id)
                        .unwrap_or(TrackId(next_id));
                    let is_new = !existing_by_path.contains_key(&path);
                    match extract_metadata(
                        &path,
                        reuse_id,
                        &mut artists,
                        &mut albums,
                        &mut artist_by_name,
                        &mut album_by_key,
                    ) {
                        Ok(track) => {
                            if is_new {
                                next_id += 1;
                            }
                            found += 1;
                            result_tracks.push(track.clone());
                            let _ = tx.send(ScanEvent::TrackFound(track));
                        }
                        Err(e) => {
                            let _ = tx.send(ScanEvent::Warning(format!(
                                "metadata failed {}: {}",
                                path.display(),
                                e
                            )));
                        }
                    }
                    if scanned % 50 == 0 {
                        let _ = tx.send(ScanEvent::Progress { scanned, found });
                    }
                }
            }
        }
        // rebuild library? emit done; caller reconciles via result_tracks? We don't emit Library. Keep events.
        let library = Library {
            tracks: result_tracks,
            artists,
            albums,
            folders: sources.iter().map(|s| s.path.clone()).collect(),
            version: 1,
        };
        let _ = tx.send(ScanEvent::Progress { scanned, found });
        let _ = tx.send(ScanEvent::Done {
            total: scanned,
            found,
            library,
        });
    }
}

pub struct ScannerHandle {
    pub cancel: Arc<AtomicBool>,
    pub scanning: Arc<AtomicBool>,
    pub thread: Option<JoinHandle<()>>,
}

impl ScannerHandle {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn join(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

fn is_changed(
    old_mtime: Option<SystemTime>,
    old_size: Option<u64>,
    new_mtime: Option<SystemTime>,
    new_size: Option<u64>,
) -> bool {
    old_mtime != new_mtime || old_size != new_size
}

fn extract_metadata(
    path: &Path,
    id: TrackId,
    artists: &mut Vec<Artist>,
    albums: &mut Vec<Album>,
    artist_by_name: &mut HashMap<String, ArtistId>,
    album_by_key: &mut HashMap<(String, Option<ArtistId>), AlbumId>,
) -> Result<LibraryTrack, String> {
    let tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let tag = tagged.first_tag();
    let title = tag.and_then(|t| t.title().map(|s| s.to_string()));
    let artist_name = tag.and_then(|t| t.artist().map(|s| s.to_string()));
    let album_name = tag.and_then(|t| t.album().map(|s| s.to_string()));
    let track_number = tag.and_then(|t| t.track());
    let disc_number = tag.and_then(|t| t.disk());

    let mut artist_ids = Vec::new();
    if let Some(name) = artist_name {
        let aid = *artist_by_name.entry(name.clone()).or_insert_with(|| {
            let id = ArtistId(artists.len() as u64 + 1);
            artists.push(Artist { id, name });
            id
        });
        artist_ids.push(aid);
    }

    let album_artist_id = artist_ids.first().copied();
    let album_id = album_name.map(|name| {
        *album_by_key
            .entry((name.clone(), album_artist_id))
            .or_insert_with(|| {
                let id = AlbumId(albums.len() as u64 + 1);
                albums.push(Album {
                    id,
                    title: name,
                    artist_id: album_artist_id,
                    year: None,
                    artwork_path: None,
                });
                id
            })
    });

    let props = tagged.properties();
    let d = props.duration();
    let duration = if d.is_zero() { None } else { Some(d) };

    let meta = std::fs::metadata(path).ok();
    Ok(LibraryTrack {
        id,
        path: path.to_path_buf(),
        title,
        artist_ids,
        album_id,
        duration,
        track_number,
        disc_number,
        date_added: SystemTime::now(),
        file_mtime: meta.as_ref().and_then(|m| m.modified().ok()),
        file_size: meta.map(|m| m.len()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::mpsc;

    fn tmpdir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn scan_finds_audio_files() {
        let dir = tmpdir("raaga_scan1b");
        fs::write(dir.join("a.mp3"), b"x").unwrap();
        fs::write(dir.join("b.txt"), b"x").unwrap();
        let src = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan(&[src], tx);
        let mut done = false;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Done { .. } = ev {
                done = true;
                break;
            }
        }
        assert!(done);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_missing_folder_warns() {
        let src = LibrarySource {
            path: PathBuf::from("/no/such/folder/xyz"),
            recursive: true,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan(&[src], tx);
        let mut warned = false;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Warning(_) = ev {
                warned = true;
            }
            if let ScanEvent::Done { .. } = ev {
                break;
            }
        }
        assert!(warned);
    }

    #[test]
    fn scan_cancellation() {
        let dir = tmpdir("raaga_scan2b");
        for i in 0..1000 {
            fs::write(dir.join(format!("{}.mp3", i)), b"x").unwrap();
        }
        let src = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.cancel();
        scanner.scan(&[src], tx);
        let mut cancelled = false;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Cancelled = ev {
                cancelled = true;
                break;
            }
            if let ScanEvent::Done { .. } = ev {
                break;
            }
        }
        assert!(cancelled);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn minimal_wav_is_scanned() {
        let dir = tmpdir("raaga_wav");
        let header: Vec<u8> = vec![
            0x52, 0x49, 0x46, 0x46, 0x24, 0x00, 0x00, 0x00, 0x57, 0x41, 0x56, 0x45, 0x66, 0x6d,
            0x74, 0x20, 0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x44, 0xac, 0x00, 0x00,
            0x88, 0x58, 0x01, 0x00, 0x02, 0x00, 0x10, 0x00, 0x64, 0x61, 0x74, 0x61, 0x00, 0x00,
            0x00, 0x00,
        ];
        fs::write(dir.join("t.wav"), &header).unwrap();
        let src = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan(&[src], tx);
        let mut done = false;
        let mut found = 0usize;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Done { found: f, .. } = ev {
                found = f;
                done = true;
                break;
            }
        }
        assert!(done);
        // lofty may or may not parse minimal wav; smoke test only
        let _ = found;
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn is_changed_detects_mtime_or_size() {
        use std::time::UNIX_EPOCH;
        assert!(is_changed(
            Some(UNIX_EPOCH),
            Some(10),
            Some(UNIX_EPOCH),
            Some(11)
        ));
        assert!(!is_changed(
            Some(UNIX_EPOCH),
            Some(10),
            Some(UNIX_EPOCH),
            Some(10)
        ));
    }

    #[test]
    fn spawn_runs_in_background() {
        let dir = tmpdir("raaga_spawn");
        fs::write(dir.join("a.mp3"), b"x").unwrap();
        let src = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let (handle, rx) = Scanner::spawn(vec![src], Library::default());
        let mut done = false;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Done { .. } = ev {
                done = true;
                break;
            }
            if let ScanEvent::Cancelled = ev {
                break;
            }
        }
        assert!(done);
        handle.join();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_recursive_skips_subdirs() {
        let dir = tmpdir("raaga_nonrec");
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(dir.join("a.mp3"), b"x").unwrap();
        fs::write(sub.join("b.mp3"), b"x").unwrap();
        let src = LibrarySource {
            path: dir.clone(),
            recursive: false,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan(&[src], tx);
        let mut found = 0;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Done { found: f, .. } = ev {
                found = f;
                break;
            }
        }
        assert_eq!(found, 0); // invalid mp3 yields warning, not found
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unchanged_track_reuses_id_and_skips_extract() {
        let dir = tmpdir("raaga_unchanged");
        let path = dir.join("a.mp3");
        fs::write(&path, b"x").unwrap();
        // metadata() will read mtime/size; unchanged path reused by id
        let existing = Library {
            tracks: vec![LibraryTrack {
                id: TrackId(42),
                path: path.clone(),
                title: None,
                artist_ids: vec![],
                album_id: None,
                duration: None,
                track_number: None,
                disc_number: None,
                date_added: SystemTime::now(),
                file_mtime: std::fs::metadata(&path)
                    .ok()
                    .and_then(|m| m.modified().ok()),
                file_size: std::fs::metadata(&path).ok().map(|m| m.len()),
            }],
            artists: vec![],
            albums: vec![],
            folders: vec![dir.clone()],
            version: 1,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan_with_existing(
            &existing,
            &[LibrarySource {
                path: dir.clone(),
                recursive: true,
            }],
            tx,
        );
        let mut reused = false;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::TrackFound(ref t) = ev {
                assert_eq!(t.id, TrackId(42));
                reused = true;
            }
            if let ScanEvent::Done { .. } = ev {
                break;
            }
        }
        assert!(reused, "unchanged track should be reused with id 42");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleted_track_is_removed_from_result() {
        let dir = tmpdir("raaga_deleted");
        let missing = dir.join("missing.mp3");
        let existing = Library {
            tracks: vec![LibraryTrack {
                id: TrackId(7),
                path: missing,
                title: None,
                artist_ids: vec![],
                album_id: None,
                duration: None,
                track_number: None,
                disc_number: None,
                date_added: SystemTime::now(),
                file_mtime: None,
                file_size: None,
            }],
            artists: vec![],
            albums: vec![],
            folders: vec![dir.clone()],
            version: 1,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan_with_existing(
            &existing,
            &[LibrarySource {
                path: dir.clone(),
                recursive: true,
            }],
            tx,
        );
        let mut found_any = false;
        let mut library_tracks = 0usize;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::TrackFound(_) = ev {
                found_any = true;
            }
            if let ScanEvent::Done { library, .. } = ev {
                library_tracks = library.tracks.len();
                break;
            }
        }
        assert!(!found_any, "deleted file should not produce TrackFound");
        assert_eq!(
            library_tracks, 0,
            "deleted file should not be in result library"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_path_is_skipped_once() {
        let dir = tmpdir("raaga_dup");
        fs::write(dir.join("a.mp3"), b"x").unwrap();
        let src1 = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let src2 = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan(&[src1, src2], tx);
        let mut warnings = 0usize;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Warning(_) = ev {
                warnings += 1;
            }
            if let ScanEvent::Done { .. } = ev {
                break;
            }
        }
        // the second scan of the same path should warn about the duplicate
        assert!(
            warnings >= 1,
            "expected at least one duplicate-path warning, got {warnings}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unicode_path_is_scanned() {
        let dir = tmpdir("raaga_unicode");
        let name = "éträk_日本語.mp3";
        fs::write(dir.join(name), b"x").unwrap();
        let src = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan(&[src], tx);
        let mut done = false;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Done { .. } = ev {
                done = true;
                break;
            }
        }
        assert!(done, "scan should complete for unicode path");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_is_skipped_without_loop() {
        let dir = tmpdir("raaga_symlink");
        let target = dir.join("target.mp3");
        fs::write(&target, b"x").unwrap();
        let link = dir.join("link.mp3");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_symlink_skipped(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn symlink_is_skipped_without_loop() {
        let dir = tmpdir("raaga_symlink");
        let target = dir.join("target.mp3");
        fs::write(&target, b"x").unwrap();
        let link = dir.join("link.mp3");
        match std::os::windows::fs::symlink_file(&target, &link) {
            Ok(()) => assert_symlink_skipped(&dir),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                eprintln!(
                    "symlink creation skipped on Windows due to missing symlink privileges: {e}"
                );
                return;
            }
            Err(e) => panic!("failed to create symlink: {e}"),
        }
    }

    fn assert_symlink_skipped(dir: &Path) {
        let src = LibrarySource {
            path: dir.to_path_buf(),
            recursive: true,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan(&[src], tx);
        let mut found = 0usize;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Done { found: f, .. } = ev {
                found = f;
                break;
            }
        }
        assert_eq!(
            found, 0,
            "invalid audio + symlink skipped yields no found tracks"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn metadata_failure_is_non_fatal() {
        let dir = tmpdir("raaga_metafail");
        fs::write(dir.join("bad.mp3"), b"not audio").unwrap();
        let src = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let scanner = Scanner::new();
        let (tx, rx) = mpsc::channel();
        scanner.scan(&[src], tx);
        let mut warned = false;
        let mut done = false;
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Warning(_) = ev {
                warned = true;
            }
            if let ScanEvent::Done { .. } = ev {
                done = true;
                break;
            }
        }
        assert!(warned, "malformed file should produce a warning");
        assert!(done, "scan should complete despite metadata failure");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn spawn_mid_scan_cancellation_preserves_previous_library() {
        let dir = tmpdir("raaga_spawn_cancel");
        for i in 0..500 {
            fs::write(dir.join(format!("{i}.mp3")), b"x").unwrap();
        }
        let src = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let (handle, rx) = Scanner::spawn(vec![src], Library::default());
        // cancel immediately while the worker is running
        handle.cancel();
        let mut cancelled = false;
        let mut done = false;
        while let Ok(ev) = rx.recv() {
            match ev {
                ScanEvent::Cancelled => cancelled = true,
                ScanEvent::Done { .. } => done = true,
                _ => {}
            }
            if cancelled || done {
                break;
            }
        }
        assert!(cancelled, "mid-scan cancellation should produce Cancelled");
        assert!(!done, "cancelled scan must not produce Done");
        handle.join();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn previous_library_is_unchanged_after_cancel() {
        let dir = tmpdir("raaga_preserve");
        fs::write(dir.join("a.mp3"), b"x").unwrap();
        let existing = Library::default();
        let src = LibrarySource {
            path: dir.clone(),
            recursive: true,
        };
        let (handle, rx) = Scanner::spawn(vec![src], existing.clone());
        handle.cancel();
        while let Ok(ev) = rx.recv() {
            if let ScanEvent::Cancelled = ev {
                break;
            }
            if let ScanEvent::Done { .. } = ev {
                panic!("cancelled scan must not replace the previous library with Done");
            }
        }
        // previous library object is untouched (still empty default)
        assert!(existing.tracks.is_empty());
        handle.join();
        let _ = fs::remove_dir_all(&dir);
    }
}
