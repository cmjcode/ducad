//! HUD performa untuk pengembang: dinyalakan dari palet perintah, dipakai
//! untuk mengisi `docs/PERF_BASELINE.md` di perangkat nyata.

use std::collections::VecDeque;

use eframe::egui;

use crate::app::DuCADApp;

#[derive(Default)]
pub struct PerfHud {
    pub visible: bool,
    /// (waktu, detik CPU) tiap frame dalam satu detik terakhir.
    frames: VecDeque<(f64, f32)>,
}

/// Jumlah frame, rata-rata, dan terburuk (ms).
#[derive(Debug, PartialEq)]
struct Summary {
    frames: usize,
    mean_ms: f32,
    worst_ms: f32,
}

impl PerfHud {
    fn record(&mut self, now: f64, cpu: f32) {
        self.frames.push_back((now, cpu));
        while self.frames.front().is_some_and(|(t, _)| now - t > 1.0) {
            self.frames.pop_front();
        }
    }

    fn summary(&self) -> Summary {
        let n = self.frames.len();
        let total: f32 = self.frames.iter().map(|(_, c)| c).sum();
        let worst = self.frames.iter().map(|(_, c)| *c).fold(0.0, f32::max);
        Summary { frames: n, mean_ms: total * 1e3 / n.max(1) as f32, worst_ms: worst * 1e3 }
    }
}

/// Puncak memori resident proses (MB).
#[cfg(unix)]
fn peak_memory_mb() -> Option<f64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` menunjuk memori yang cukup; getrusage mengisinya penuh
    // bila mengembalikan 0.
    let usage = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0 {
            return None;
        }
        usage.assume_init()
    };
    // Apple melaporkan byte, Linux kilobyte.
    let unit = if cfg!(target_vendor = "apple") { 1.0 } else { 1024.0 };
    Some(usage.ru_maxrss as f64 * unit / (1024.0 * 1024.0))
}

#[cfg(not(unix))]
fn peak_memory_mb() -> Option<f64> {
    None
}

impl DuCADApp {
    /// Tidak meminta repaint sendiri, supaya angka "diam" tetap jujur.
    pub fn show_perf_hud(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if !self.perf_hud.visible {
            return;
        }
        let now = ctx.input(|i| i.time);
        self.perf_hud.record(now, frame.info().cpu_usage.unwrap_or(0.0));
        let s = self.perf_hud.summary();
        let memory = peak_memory_mb().map_or_else(|| "?".to_owned(), |mb| format!("{mb:.0}"));
        let text = ducad_i18n::t!(
            "perf-hud",
            frames = s.frames,
            mean = format!("{:.1}", s.mean_ms),
            worst = format!("{:.1}", s.worst_ms),
            memory = memory,
            power = format!("{:?}", crate::platform::power_hint())
        );
        let area = self.layout.content;
        egui::Area::new(egui::Id::unique("ducad-perf-hud"))
            .enabled(false)
            .interactable(false)
            .fixed_pos(egui::pos2(area.center().x, area.top() + 74.0))
            .pivot(egui::Align2::CENTER_TOP)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ducad_ui::theme::pill_frame()
                    .show(ui, |ui| ui.label(egui::RichText::new(text).size(11.0).monospace()));
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_second_counts() {
        let mut hud = PerfHud::default();
        for (t, ms) in [(0.0, 50.0), (1.5, 2.0), (2.0, 4.0)] {
            hud.record(t, ms / 1e3);
        }
        let s = hud.summary();
        assert_eq!(s.frames, 2);
        assert!((s.mean_ms - 3.0).abs() < 1e-3 && (s.worst_ms - 4.0).abs() < 1e-3);
    }

    #[cfg(unix)]
    #[test]
    fn peak_memory_is_plausible() {
        let mb = peak_memory_mb().unwrap();
        assert!((1.0..200_000.0).contains(&mb), "{mb}");
    }
}
