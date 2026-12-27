#![allow(dead_code)]
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum VisualizerMode {
    #[default]
    Spectrum,
    Waveform,
    Orbit,
    Particles,
    Dual,
}

pub fn render_visualizer(
    frame: &mut Frame,
    area: Rect,
    mode: VisualizerMode,
    data: Option<&crate::audio::visualizer::VisualizerFrame>,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    match mode {
        VisualizerMode::Spectrum => render_spectrum(frame, area, data),
        VisualizerMode::Waveform => render_waveform(frame, area, data),
        VisualizerMode::Orbit => render_orbit(frame, area, data),
        VisualizerMode::Particles => render_particles(frame, area, data),
        VisualizerMode::Dual => {
            let half = area.height / 2;
            let top = Rect::new(area.x, area.y, area.width, half);
            let bottom = Rect::new(area.x, area.y + half, area.width, area.height - half);
            render_spectrum(frame, top, data);
            render_waveform(frame, bottom, data);
        }
    }
}

fn render_spectrum(
    frame: &mut Frame,
    area: Rect,
    data: Option<&crate::audio::visualizer::VisualizerFrame>,
) {
    let Some(d) = data else {
        return;
    };
    let bars = d.bands.len().min(area.width as usize);
    for (i, b) in d.bands.iter().take(bars).enumerate() {
        let h = (*b * area.height as f32) as u16;
        if h == 0 {
            continue;
        }
        let x = area.x + i as u16;
        let y = area.y + area.height.saturating_sub(h);
        for yy in y..area.y + area.height {
            frame
                .buffer_mut()
                .set_string(x, yy, "█", Style::default().fg(Color::Cyan));
        }
    }
}

fn render_waveform(
    frame: &mut Frame,
    area: Rect,
    data: Option<&crate::audio::visualizer::VisualizerFrame>,
) {
    let Some(d) = data else {
        return;
    };
    let mid = area.y + area.height / 2;
    for (i, s) in d.waveform.iter().enumerate() {
        if i as u16 >= area.width {
            break;
        }
        let y = mid
            .saturating_add((*s * area.height as f32 / 2.0) as i16 as u16)
            .min(area.y + area.height - 1);
        frame
            .buffer_mut()
            .set_string(area.x + i as u16, y, "·", Style::default().fg(Color::Green));
    }
}

fn render_orbit(
    frame: &mut Frame,
    area: Rect,
    data: Option<&crate::audio::visualizer::VisualizerFrame>,
) {
    let Some(d) = data else {
        return;
    };
    let cx = area.x + area.width / 2;
    let cy = area.y + area.height / 2;
    for (i, b) in d.bands.iter().enumerate() {
        let angle = i as f32 / d.bands.len() as f32 * std::f32::consts::TAU;
        let r = (*b * (area.width.min(area.height) as f32 / 2.0)) as i16;
        let x = cx as i16 + (angle.cos() * r as f32) as i16;
        let y = cy as i16 + (angle.sin() * r as f32) as i16;
        if x >= area.x as i16
            && x < (area.x + area.width) as i16
            && y >= area.y as i16
            && y < (area.y + area.height) as i16
        {
            frame.buffer_mut().set_string(
                x as u16,
                y as u16,
                "•",
                Style::default().fg(Color::Magenta),
            );
        }
    }
}

fn render_particles(
    frame: &mut Frame,
    area: Rect,
    data: Option<&crate::audio::visualizer::VisualizerFrame>,
) {
    let Some(d) = data else {
        return;
    };
    let count = (d.rms * 40.0) as usize + 5;
    for i in 0..count {
        let x = area.x + ((i as u16 * 37) % area.width);
        let y = area.y + ((i as u16 * 73) % area.height);
        frame
            .buffer_mut()
            .set_string(x, y, "·", Style::default().fg(Color::Yellow));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VisualizerSettings {
    pub default_mode: VisualizerMode,
    pub speed: f32,
    pub intensity: f32,
    pub beat_reactive: bool,
}

impl Default for VisualizerSettings {
    fn default() -> Self {
        Self {
            default_mode: VisualizerMode::Spectrum,
            speed: 1.0,
            intensity: 1.0,
            beat_reactive: true,
        }
    }
}

impl VisualizerSettings {
    pub fn validated(self) -> Self {
        Self {
            speed: self.speed.clamp(0.1, 5.0),
            intensity: self.intensity.clamp(0.1, 5.0),
            ..self
        }
    }
}
