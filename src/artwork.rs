use std::io::{Cursor, IsTerminal};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use image::{DynamicImage, GenericImageView, ImageDecoder, Limits};
use ratatui::layout::Size;
use ratatui_image::Resize;
use ratatui_image::picker::cap_parser::QueryStdioOptions;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::Protocol;

use crate::audio::state::CoverArt;

/// Large artwork bucket, in terminal cells.
pub const LARGE_TARGET: ArtTarget = ArtTarget {
    width: 28,
    height: 14,
};

/// Small artwork bucket, in terminal cells.
pub const SMALL_TARGET: ArtTarget = ArtTarget {
    width: 20,
    height: 10,
};

const LARGE_MIN_WIDTH: u16 = 72;
const LARGE_MIN_HEIGHT: u16 = 23;
const SMALL_MIN_WIDTH: u16 = 56;
const SMALL_MIN_HEIGHT: u16 = 19;

/// Maximum embedded artwork bytes accepted from the audio worker.
///
/// Matches the cap used by the audio metadata extractor; artwork larger than
/// this should never reach the UI, but re-checking keeps the worker safe if the
/// source changes.
const MAX_ARTWORK_BYTES: usize = 2 * 1024 * 1024;

/// Maximum decoded image dimension, in pixels.
const MAX_DECODED_DIMENSION: u32 = 8192;

/// Maximum decoded pixel count, guarding against decompression bombs.
const MAX_DECODED_PIXELS: u64 = 16 * 1024 * 1024;

/// Maximum decoder allocation, in bytes.
const MAX_DECODED_ALLOCATION: u64 = 64 * 1024 * 1024;

/// Number of encoded artworks kept in the LRU cache.
const CACHE_ENTRIES: usize = 4;

/// A fixed artwork size, in terminal cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArtTarget {
    pub width: u16,
    pub height: u16,
}

/// Selects the artwork bucket for a terminal size, or `None` when artwork
/// would crowd out the metadata or the terminal is too small.
pub fn art_target(width: u16, height: u16) -> Option<ArtTarget> {
    if width >= LARGE_MIN_WIDTH && height >= LARGE_MIN_HEIGHT {
        Some(LARGE_TARGET)
    } else if width >= SMALL_MIN_WIDTH && height >= SMALL_MIN_HEIGHT {
        Some(SMALL_TARGET)
    } else {
        None
    }
}

/// Decodes and encodes artwork in the background.
///
/// The engine owns the picker and a dedicated worker thread. The UI thread only
/// submits jobs and polls completed protocols, never decoding or encoding.
pub struct ArtworkEngine {
    job_tx: Option<Sender<ArtworkRequest>>,
    results: Receiver<ArtworkResult>,
    worker: Option<thread::JoinHandle<()>>,
    next_job_id: u64,
    jobs_submitted: u64,
    failed: Option<CacheKey>,
    desired: Option<Desired>,
    current: Option<Cached>,
    in_flight: Option<InFlight>,
    pending: Option<Pending>,
    cache: Vec<(CacheKey, Protocol)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Desired {
    track_id: u64,
    target: ArtTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CacheKey {
    track_id: u64,
    target: ArtTarget,
}

struct Cached {
    key: CacheKey,
    protocol: Protocol,
}

struct InFlight {
    job_id: u64,
    key: CacheKey,
}

struct Pending {
    job_id: u64,
    key: CacheKey,
    data: Arc<[u8]>,
}

struct ArtworkRequest {
    job_id: u64,
    track_id: u64,
    data: Arc<[u8]>,
    target: ArtTarget,
}

struct ArtworkResult {
    job_id: u64,
    track_id: u64,
    target: ArtTarget,
    protocol: Option<Protocol>,
}

impl ArtworkEngine {
    /// Creates the engine and starts its worker thread with `picker`.
    pub fn new(picker: Picker) -> Self {
        let (job_tx, job_rx) = mpsc::channel();
        let (result_tx, results) = mpsc::channel();
        let worker = thread::spawn(move || worker_loop(picker, job_rx, result_tx));

        Self {
            job_tx: Some(job_tx),
            results,
            worker: Some(worker),
            next_job_id: 0,
            jobs_submitted: 0,
            failed: None,
            desired: None,
            current: None,
            in_flight: None,
            pending: None,
            cache: Vec::new(),
        }
    }

    /// Aligns the engine with the current track, artwork, and target.
    ///
    /// Missing artwork or a missing target clears the display. The call is
    /// idempotent: it only submits work when the desired key is not already
    /// cached, in flight, or pending.
    pub fn sync(&mut self, track_id: u64, artwork: Option<&CoverArt>, target: Option<ArtTarget>) {
        let Some(target) = target else {
            self.clear();
            return;
        };
        let Some(artwork) = artwork else {
            self.desired = None;
            self.current = None;
            self.pending = None;
            self.failed = None;
            return;
        };

        let key = CacheKey { track_id, target };
        let desired = Desired { track_id, target };

        if self.desired == Some(desired)
            && self
                .current
                .as_ref()
                .is_some_and(|current| current.key == key)
        {
            return;
        }

        if let Some(protocol) = self.cache_get(&key) {
            self.desired = Some(desired);
            self.current = Some(Cached { key, protocol });
            return;
        }

        if self.desired == Some(desired) && (self.in_flight_is(&key) || self.pending_is(&key)) {
            return;
        }

        // A failed key must not leave another track's protocol current, and must
        // not be resubmitted while its failure stands. Reset the display to this
        // key so a late result for the previous key cannot become current.
        if self.failed == Some(key) {
            self.desired = Some(desired);
            self.current = None;
            return;
        }

        self.desired = Some(desired);
        self.current = None;
        self.submit(track_id, artwork, target);
    }

    /// Polls for completed artwork without blocking.
    pub fn poll(&mut self) {
        while let Ok(result) = self.results.try_recv() {
            let key = CacheKey {
                track_id: result.track_id,
                target: result.target,
            };
            if let Some(protocol) = result.protocol {
                self.cache_insert(key, protocol.clone());
                if self.desired
                    == Some(Desired {
                        track_id: result.track_id,
                        target: result.target,
                    })
                {
                    self.current = Some(Cached { key, protocol });
                }
                if self.failed == Some(key) {
                    self.failed = None;
                }
            } else {
                self.failed = Some(key);
            }

            if self
                .in_flight
                .as_ref()
                .is_some_and(|job| job.job_id == result.job_id)
            {
                self.in_flight = None;
            }

            if self.in_flight.is_none()
                && let Some(pending) = self.pending.take()
            {
                self.in_flight = Some(InFlight {
                    job_id: pending.job_id,
                    key: pending.key,
                });
                let request = ArtworkRequest {
                    job_id: pending.job_id,
                    track_id: pending.key.track_id,
                    data: pending.data,
                    target: pending.key.target,
                };
                match self.job_tx.as_ref() {
                    Some(tx) if tx.send(request).is_ok() => continue,
                    _ => {
                        self.job_tx = None;
                        self.in_flight = None;
                        return;
                    }
                }
            }
        }
    }

    /// Returns the protocol for the current track/target, if ready.
    pub fn current_protocol(&self) -> Option<&Protocol> {
        let desired = self.desired.as_ref()?;
        let current = self.current.as_ref()?;
        (current.key
            == CacheKey {
                track_id: desired.track_id,
                target: desired.target,
            })
        .then_some(&current.protocol)
    }

    /// Returns the target for the current artwork request, if any.
    ///
    /// This is `None` when there is no track with artwork, which lets callers
    /// avoid reserving an artwork column that would only show a placeholder.
    pub fn desired_target(&self) -> Option<ArtTarget> {
        self.desired.map(|desired| desired.target)
    }

    /// Clears the displayed artwork. Cached entries are retained.
    pub fn clear(&mut self) {
        self.desired = None;
        self.current = None;
        self.pending = None;
        self.failed = None;
    }

    fn submit(&mut self, track_id: u64, artwork: &CoverArt, target: ArtTarget) {
        let key = CacheKey { track_id, target };
        if self.pending_is(&key) {
            return;
        }

        let request = ArtworkRequest {
            job_id: self.next_job_id,
            track_id,
            data: artwork.data.clone(),
            target,
        };
        self.next_job_id += 1;
        self.jobs_submitted += 1;

        if self.in_flight.is_some() {
            self.pending = Some(Pending {
                job_id: request.job_id,
                key,
                data: request.data,
            });
        } else {
            self.in_flight = Some(InFlight {
                job_id: request.job_id,
                key,
            });
            let Some(tx) = self.job_tx.as_ref() else {
                self.in_flight = None;
                return;
            };
            if tx.send(request).is_err() {
                self.in_flight = None;
                self.job_tx = None;
            }
        }
    }

    fn in_flight_is(&self, key: &CacheKey) -> bool {
        self.in_flight.as_ref().is_some_and(|job| job.key == *key)
    }

    fn pending_is(&self, key: &CacheKey) -> bool {
        self.pending.as_ref().is_some_and(|job| job.key == *key)
    }

    fn cache_get(&mut self, key: &CacheKey) -> Option<Protocol> {
        let position = self
            .cache
            .iter()
            .position(|(cached_key, _)| cached_key == key)?;
        let (_, protocol) = self.cache.remove(position);
        self.cache.push((*key, protocol.clone()));
        Some(protocol)
    }

    fn cache_insert(&mut self, key: CacheKey, protocol: Protocol) {
        if let Some(position) = self
            .cache
            .iter()
            .position(|(cached_key, _)| cached_key == &key)
        {
            let (_, protocol) = self.cache.remove(position);
            self.cache.push((key, protocol));
        } else {
            self.cache.push((key, protocol));
            if self.cache.len() > CACHE_ENTRIES {
                self.cache.remove(0);
            }
        }
    }
}

impl Drop for ArtworkEngine {
    fn drop(&mut self) {
        // Dropping the job sender stops the worker once it drains the queue;
        // joining keeps shutdown deterministic.
        self.job_tx = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn worker_loop(mut picker: Picker, jobs: Receiver<ArtworkRequest>, results: Sender<ArtworkResult>) {
    while let Ok(request) = jobs.recv() {
        let protocol = encode(&mut picker, &request);
        if results
            .send(ArtworkResult {
                job_id: request.job_id,
                track_id: request.track_id,
                target: request.target,
                protocol,
            })
            .is_err()
        {
            break;
        }
    }
}

fn encode(picker: &mut Picker, request: &ArtworkRequest) -> Option<Protocol> {
    if request.data.len() > MAX_ARTWORK_BYTES {
        return None;
    }
    let image = decode_artwork(&request.data)?;
    let font = picker.font_size();
    let target_width = u32::from(request.target.width) * u32::from(font.width);
    let target_height = u32::from(request.target.height) * u32::from(font.height);
    let aspect = f64::from(target_width) / f64::from(target_height);
    let cropped = center_crop_aspect(image, aspect);
    picker
        .new_protocol(
            cropped,
            Size::new(request.target.width, request.target.height),
            Resize::Scale(Some(image::imageops::FilterType::Triangle)),
        )
        .ok()
}

fn artwork_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODED_DIMENSION);
    limits.max_image_height = Some(MAX_DECODED_DIMENSION);
    limits.max_alloc = Some(MAX_DECODED_ALLOCATION);
    limits
}

fn decode_artwork(data: &[u8]) -> Option<DynamicImage> {
    // First pass: read the header and validate dimensions before allocating a
    // decoded buffer, so decompression bombs cannot exhaust memory.
    let mut probe = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    probe.limits(artwork_limits());
    let decoder = probe.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    if u64::from(width) * u64::from(height) > MAX_DECODED_PIXELS {
        return None;
    }
    drop(decoder);

    // Second pass: decode. Limits are re-applied and dimensions validated.
    let reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    reader.decode().ok()
}

fn center_crop_aspect(image: DynamicImage, aspect: f64) -> DynamicImage {
    let (width, height) = image.dimensions();
    let image_aspect = f64::from(width) / f64::from(height);
    let (crop_width, crop_height) = if image_aspect > aspect {
        let crop_height = height;
        let crop_width = (f64::from(height) * aspect).round().min(f64::from(width)) as u32;
        (crop_width, crop_height)
    } else {
        let crop_width = width;
        let crop_height = (f64::from(width) / aspect).round().min(f64::from(height)) as u32;
        (crop_width, crop_height)
    };

    let x = (width - crop_width) / 2;
    let y = (height - crop_height) / 2;
    image.crop_imm(x, y, crop_width, crop_height)
}

/// Detects the terminal's artwork capabilities.
///
/// Returns `None` when artwork is disabled or the terminal is not a TTY. The
/// picker is queried before raw mode/alternate screen are enabled so terminal
/// replies cannot be mistaken for key events. Unsupported or ambiguous
/// terminals (tmux, screen, known-problematic terminals) fall back to
/// halfblocks, and an explicit `RAAGA_ARTWORK_PROTOCOL` overrides detection.
pub fn detect_picker() -> Option<Picker> {
    if std::env::var("RAAGA_ARTWORK").ok().as_deref() == Some("0") {
        return None;
    }
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return None;
    }

    let override_protocol = env_protocol();
    if override_protocol == Some(ProtocolType::Halfblocks) {
        return Some(Picker::halfblocks());
    }
    if override_protocol.is_none() && force_halfblocks() {
        return Some(Picker::halfblocks());
    }

    let mut picker = Picker::from_query_stdio_with_options(QueryStdioOptions {
        timeout_ms: 500,
        ..Default::default()
    })
    .unwrap_or_else(|_| Picker::halfblocks());

    if let Some(protocol) = override_protocol {
        picker.set_protocol_type(protocol);
    }
    Some(picker)
}

/// Parses `RAAGA_ARTWORK_PROTOCOL`, returning `None` for `auto`/unset/invalid.
fn env_protocol() -> Option<ProtocolType> {
    parse_protocol(&std::env::var("RAAGA_ARTWORK_PROTOCOL").ok()?)
}

fn parse_protocol(raw: &str) -> Option<ProtocolType> {
    match raw.to_ascii_lowercase().as_str() {
        "auto" => None,
        "kitty" => Some(ProtocolType::Kitty),
        "sixel" => Some(ProtocolType::Sixel),
        "iterm2" => Some(ProtocolType::Iterm2),
        "halfblocks" | "half_blocks" | "unicode" => Some(ProtocolType::Halfblocks),
        _ => None,
    }
}

/// Terminals where graphics protocols are unreliable or unsupported.
fn force_halfblocks() -> bool {
    if std::env::var_os("TMUX").is_some() || std::env::var_os("STY").is_some() {
        return true;
    }
    let term_program = std::env::var("TERM_PROGRAM").unwrap_or_default();
    if matches!(
        term_program.as_str(),
        "WarpTerminal" | "Konsole" | "Alacritty" | "Contour" | "ctx"
    ) {
        return true;
    }
    std::env::var("TERM")
        .map(|term| term.contains("konsole"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, GenericImageView, ImageBuffer, Rgb};
    use ratatui::layout::Size;
    use ratatui_image::picker::Picker;
    use std::time::{Duration, Instant};

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let buffer = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let image = DynamicImage::ImageRgb8(buffer);
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
        cursor.into_inner()
    }

    fn cover(data: Vec<u8>) -> CoverArt {
        CoverArt {
            data: Arc::from(data.as_slice()),
            mime_type: Some("image/png".to_string()),
        }
    }

    fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
        let buffer = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, (x + y) as u8])
        });
        let image = DynamicImage::ImageRgb8(buffer);
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Jpeg)
            .expect("encode jpeg");
        cursor.into_inner()
    }

    fn wait_for_artwork(engine: &mut ArtworkEngine) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            engine.poll();
            if engine.current_protocol().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("artwork was not encoded");
    }

    fn wait_for_failed(engine: &mut ArtworkEngine, track_id: u64, target: ArtTarget) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let key = CacheKey { track_id, target };
        while Instant::now() < deadline {
            engine.poll();
            if engine.failed == Some(key) && engine.in_flight.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("artwork did not fail");
    }

    #[test]
    fn art_target_selects_buckets() {
        assert_eq!(art_target(80, 24), Some(LARGE_TARGET));
        assert_eq!(art_target(120, 40), Some(LARGE_TARGET));
        assert_eq!(art_target(60, 20), Some(SMALL_TARGET));
        assert_eq!(art_target(71, 22), Some(SMALL_TARGET));
        assert_eq!(art_target(55, 19), None);
        assert_eq!(art_target(60, 18), None);
        assert_eq!(art_target(40, 12), None);
        assert_eq!(art_target(20, 5), None);
    }

    #[test]
    fn center_crop_aspect_keeps_centered_pixels() {
        let image = DynamicImage::ImageRgb8(ImageBuffer::from_fn(4, 2, |x, y| {
            Rgb([x as u8, y as u8, 0])
        }));
        let cropped = center_crop_aspect(image, 1.0);
        assert_eq!(cropped.dimensions(), (2, 2));
        let rgba = cropped.to_rgba8();
        assert_eq!(rgba.get_pixel(0, 0).0, [1, 0, 0, 255]);
        assert_eq!(rgba.get_pixel(1, 0).0, [2, 0, 0, 255]);
    }

    #[test]
    fn center_crop_aspect_matches_target_ratio() {
        let image = DynamicImage::ImageRgb8(ImageBuffer::from_fn(100, 40, |x, y| {
            Rgb([x as u8, y as u8, 0])
        }));
        let cropped = center_crop_aspect(image, 2.0);
        assert_eq!(cropped.dimensions(), (80, 40));
        let rgba = cropped.to_rgba8();
        assert_eq!(rgba.get_pixel(0, 0).0, [10, 0, 0, 255]);
        assert_eq!(rgba.get_pixel(79, 39).0, [89, 39, 0, 255]);
    }

    fn png_chunk(chunk_type: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(chunk_type);
        out.extend_from_slice(data);
        let mut crc: u32 = 0xFFFF_FFFF;
        for byte in chunk_type.iter().chain(data) {
            crc ^= *byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        out.extend_from_slice(&(!crc).to_be_bytes());
        out
    }

    fn png_with_dimensions(width: u32, height: u32) -> Vec<u8> {
        let mut out = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        out.extend(png_chunk(b"IHDR", &ihdr));
        out.extend(png_chunk(b"IDAT", &[]));
        out.extend(png_chunk(b"IEND", &[]));
        out
    }

    #[test]
    fn decode_accepts_valid_png() {
        let image = decode_artwork(&png_bytes(8, 8)).expect("valid png decodes");
        assert_eq!(image.dimensions(), (8, 8));
    }

    #[test]
    fn decode_rejects_oversized_dimensions() {
        let data = png_with_dimensions(20_000, 20_000);
        assert!(decode_artwork(&data).is_none());
    }

    #[test]
    fn decode_rejects_malformed_data() {
        assert!(decode_artwork(b"not an image").is_none());
        assert!(decode_artwork(&[]).is_none());
    }

    #[test]
    fn engine_encodes_artwork_for_target() {
        let artwork = cover(png_bytes(64, 48));
        let mut engine = ArtworkEngine::new(Picker::halfblocks());
        engine.sync(7, Some(&artwork), Some(LARGE_TARGET));
        wait_for_artwork(&mut engine);
        let protocol = engine.current_protocol().expect("artwork encoded");
        assert_eq!(
            protocol.size(),
            Size::new(LARGE_TARGET.width, LARGE_TARGET.height)
        );
    }

    #[test]
    fn engine_cache_restores_previous_track() {
        let first = cover(png_bytes(32, 32));
        let second = cover(png_bytes(40, 40));
        let mut engine = ArtworkEngine::new(Picker::halfblocks());

        engine.sync(1, Some(&first), Some(LARGE_TARGET));
        wait_for_artwork(&mut engine);
        engine.sync(2, Some(&second), Some(LARGE_TARGET));
        wait_for_artwork(&mut engine);

        // Restoring track 1 must hit the cache synchronously.
        engine.sync(1, Some(&first), Some(LARGE_TARGET));
        assert!(engine.current_protocol().is_some());
    }

    #[test]
    fn engine_clears_without_artwork() {
        let artwork = cover(png_bytes(16, 16));
        let mut engine = ArtworkEngine::new(Picker::halfblocks());
        engine.sync(1, Some(&artwork), Some(SMALL_TARGET));
        wait_for_artwork(&mut engine);
        engine.sync(2, None, Some(SMALL_TARGET));
        assert!(engine.current_protocol().is_none());
    }

    #[test]
    fn engine_encodes_jpeg_artwork() {
        let artwork = cover(jpeg_bytes(80, 40));
        let mut engine = ArtworkEngine::new(Picker::halfblocks());
        engine.sync(9, Some(&artwork), Some(SMALL_TARGET));
        wait_for_artwork(&mut engine);
        let protocol = engine.current_protocol().expect("jpeg artwork encoded");
        assert_eq!(
            protocol.size(),
            Size::new(SMALL_TARGET.width, SMALL_TARGET.height)
        );
    }

    #[test]
    fn engine_clears_current_on_track_change() {
        let first = cover(png_bytes(32, 32));
        let second = cover(png_bytes(40, 40));
        let mut engine = ArtworkEngine::new(Picker::halfblocks());
        engine.sync(1, Some(&first), Some(SMALL_TARGET));
        wait_for_artwork(&mut engine);
        assert!(engine.current_protocol().is_some());

        engine.sync(2, Some(&second), Some(SMALL_TARGET));
        assert!(engine.current_protocol().is_none());
        wait_for_artwork(&mut engine);
        assert!(engine.current_protocol().is_some());
    }

    #[test]
    fn parses_artwork_protocol_override() {
        assert_eq!(parse_protocol("kitty"), Some(ProtocolType::Kitty));
        assert_eq!(parse_protocol("SIXEL"), Some(ProtocolType::Sixel));
        assert_eq!(parse_protocol("iTerm2"), Some(ProtocolType::Iterm2));
        assert_eq!(
            parse_protocol("Half_Blocks"),
            Some(ProtocolType::Halfblocks)
        );
        assert_eq!(parse_protocol("auto"), None);
        assert_eq!(parse_protocol("bogus"), None);
    }

    #[test]
    fn engine_does_not_resubmit_failed_artwork() {
        let bad = cover(b"not an image".to_vec());
        let mut engine = ArtworkEngine::new(Picker::halfblocks());
        engine.sync(3, Some(&bad), Some(SMALL_TARGET));

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            engine.poll();
            if engine.failed
                == Some(CacheKey {
                    track_id: 3,
                    target: SMALL_TARGET,
                })
                && engine.in_flight.is_none()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            engine.failed,
            Some(CacheKey {
                track_id: 3,
                target: SMALL_TARGET
            })
        );

        let submitted = engine.jobs_submitted;
        for _ in 0..50 {
            engine.sync(3, Some(&bad), Some(SMALL_TARGET));
            engine.poll();
        }
        assert_eq!(engine.jobs_submitted, submitted);
    }

    #[test]
    fn switching_to_failed_track_clears_previous_artwork() {
        let bad = cover(b"not an image".to_vec());
        let good = cover(png_bytes(32, 32));
        let mut engine = ArtworkEngine::new(Picker::halfblocks());

        engine.sync(1, Some(&bad), Some(SMALL_TARGET));
        wait_for_failed(&mut engine, 1, SMALL_TARGET);

        engine.sync(2, Some(&good), Some(SMALL_TARGET));
        // Switch back before polling track 2's result; it is still in flight.
        engine.sync(1, Some(&bad), Some(SMALL_TARGET));

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            engine.poll();
            if engine.cache.iter().any(|(key, _)| {
                *key == CacheKey {
                    track_id: 2,
                    target: SMALL_TARGET,
                }
            }) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        assert!(engine.current_protocol().is_none());
        assert_eq!(
            engine.desired,
            Some(Desired {
                track_id: 1,
                target: SMALL_TARGET
            })
        );
    }

    #[test]
    fn poll_success_does_not_clear_other_track_failure() {
        let bad = cover(b"not an image".to_vec());
        let good = cover(png_bytes(32, 32));
        let mut engine = ArtworkEngine::new(Picker::halfblocks());

        engine.sync(1, Some(&bad), Some(SMALL_TARGET));
        wait_for_failed(&mut engine, 1, SMALL_TARGET);

        engine.sync(2, Some(&good), Some(SMALL_TARGET));
        wait_for_artwork(&mut engine);

        assert_eq!(
            engine.failed,
            Some(CacheKey {
                track_id: 1,
                target: SMALL_TARGET
            })
        );
    }
}
