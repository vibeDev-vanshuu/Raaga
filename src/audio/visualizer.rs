#![allow(clippy::items_after_test_module)]
use rustfft::{FftPlanner, num_complex::Complex};
use std::f32::consts::PI;

/// Number of FFT bins grouped into display bands.
#[allow(dead_code)]
pub const BANDS: usize = 32;

/// Smoothed visualization frame produced by the DSP worker.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct VisualizerFrame {
    pub bands: [f32; BANDS],
    pub waveform: [f32; 256],
    pub beat: f32,
    pub rms: f32,
}

/// Stateless FFT + band aggregation helper.
#[allow(dead_code)]
pub struct SpectrumAnalyzer {
    fft_size: usize,
    planner: FftPlanner<f32>,
}

#[allow(dead_code)]
impl SpectrumAnalyzer {
    pub fn new(fft_size: usize) -> Self {
        Self {
            fft_size,
            planner: FftPlanner::new(),
        }
    }

    /// Compute normalized band magnitudes from a window of mono samples.
    pub fn analyze(&mut self, samples: &[f32]) -> [f32; BANDS] {
        let mut input: Vec<Complex<f32>> = (0..self.fft_size)
            .map(|i| {
                let s = samples.get(i).copied().unwrap_or(0.0);
                let w = 0.5 - 0.5 * (2.0 * PI * i as f32 / (self.fft_size as f32 - 1.0)).cos();
                Complex::new(s * w, 0.0)
            })
            .collect();
        let fft = self.planner.plan_fft_forward(self.fft_size);
        fft.process(&mut input);

        let mut bands = [0.0f32; BANDS];
        let half = self.fft_size / 2;
        for (i, c) in input.iter().take(half).enumerate() {
            let mag = c.norm() / half as f32;
            let band = (i as f32 / half as f32 * BANDS as f32) as usize;
            let band = band.min(BANDS - 1);
            if mag > bands[band] {
                bands[band] = mag;
            }
        }
        // normalize
        let max = bands.iter().copied().fold(0.0f32, f32::max).max(1e-6);
        for b in &mut bands {
            *b = (*b / max).clamp(0.0, 1.0);
        }
        bands
    }
}

/// Simple spectral-flux beat detector.
#[allow(dead_code)]
pub struct BeatDetector {
    prev_bands: [f32; BANDS],
    threshold: f32,
}

impl Default for BeatDetector {
    fn default() -> Self {
        Self {
            prev_bands: [0.0; BANDS],
            threshold: 0.3,
        }
    }
}

#[allow(dead_code)]
impl BeatDetector {
    pub fn update(&mut self, bands: &[f32; BANDS]) -> f32 {
        let mut flux = 0.0f32;
        for (i, b) in bands.iter().enumerate() {
            let d = *b - self.prev_bands[i];
            if d > 0.0 {
                flux += d;
            }
            self.prev_bands[i] = *b;
        }
        if flux > self.threshold {
            (flux / self.threshold).min(1.0)
        } else {
            0.0
        }
    }
}

impl Default for VisualizerFrame {
    fn default() -> Self {
        Self {
            bands: [0.0; BANDS],
            waveform: [0.0; 256],
            beat: 0.0,
            rms: 0.0,
        }
    }
}

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

/// Bounded sample queue for non-blocking handoff.
#[allow(dead_code)]
pub struct SampleQueue {
    tx: SyncSender<Vec<f32>>,
    rx: Receiver<Vec<f32>>,
    capacity: usize,
}

#[allow(dead_code)]
impl SampleQueue {
    pub fn new(capacity: usize) -> Self {
        let (tx, rx) = sync_channel(capacity);
        Self { tx, rx, capacity }
    }

    pub fn push(&self, samples: Vec<f32>) -> bool {
        self.tx.try_send(samples).is_ok()
    }

    pub fn pop(&self) -> Option<Vec<f32>> {
        self.rx.try_recv().ok()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }
}

/// Shared latest frame.
#[allow(dead_code)]
pub type SharedFrame = Arc<Mutex<Option<VisualizerFrame>>>;

#[allow(dead_code)]
pub fn new_shared_frame() -> SharedFrame {
    Arc::new(Mutex::new(None))
}

#[allow(dead_code)]
pub fn spawn_dsp_worker(
    rx: std::sync::mpsc::Receiver<Vec<f32>>,
    frame: SharedFrame,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut analyzer = SpectrumAnalyzer::new(1024);
        let mut beat = BeatDetector::default();
        while let Ok(samples) = rx.recv() {
            if samples.is_empty() {
                continue;
            }
            let bands = analyzer.analyze(&samples);
            let b = beat.update(&bands);
            let rms = (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt();
            let mut wf = [0.0f32; 256];
            for (i, v) in samples.iter().take(256).enumerate() {
                wf[i] = *v;
            }
            let f = VisualizerFrame {
                bands,
                waveform: wf,
                beat: b,
                rms,
            };
            if let Ok(mut g) = frame.lock() {
                *g = Some(f);
            }
        }
    })
}

#[cfg(test)]
mod pipeline_tests {
    use super::*;

    #[test]
    fn sample_queue_drops_when_full() {
        let q = SampleQueue::new(1);
        assert!(q.push(vec![1.0]));
        assert!(!q.push(vec![2.0]));
        assert_eq!(q.pop().unwrap(), vec![1.0]);
    }

    #[test]
    fn analyze_produces_bands() {
        let mut a = SpectrumAnalyzer::new(256);
        let samples = vec![0.0f32; 256];
        let bands = a.analyze(&samples);
        assert_eq!(bands.len(), BANDS);
    }
}

use rodio::source::Source;
use rodio::{ChannelCount, Sample, SampleRate};
use std::time::Duration;

#[allow(dead_code)]
pub struct TapSource<S> {
    inner: S,
    queue: std::sync::mpsc::SyncSender<Vec<f32>>,
    buffer: Vec<f32>,
    flush_size: usize,
}

#[allow(dead_code)]
impl<S> TapSource<S>
where
    S: Source<Item = Sample>,
{
    pub fn new(inner: S, queue: std::sync::mpsc::SyncSender<Vec<f32>>) -> Self {
        Self {
            inner,
            queue,
            buffer: Vec::with_capacity(1024),
            flush_size: 1024,
        }
    }

    fn flush(&mut self) {
        if !self.buffer.is_empty() {
            let _ = self.queue.try_send(std::mem::take(&mut self.buffer));
            self.buffer = Vec::with_capacity(self.flush_size);
        }
    }
}

impl<S> Iterator for TapSource<S>
where
    S: Source<Item = Sample>,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let s = self.inner.next()?;
        self.buffer.push(s);
        if self.buffer.len() >= self.flush_size {
            self.flush();
        }
        Some(s)
    }
}

impl<S> Source for TapSource<S>
where
    S: Source<Item = Sample>,
{
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.flush();
        self.inner.try_seek(pos)
    }
}
