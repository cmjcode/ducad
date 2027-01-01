//! Panel "Verify": gerbang rilis `ducad.verify/1` dari editor.
//!
//! Alur dari atas ke bawah: pilih part dan spec, tekan satu tombol, baca
//! putusan. Putusan selalu tampil sebagai ikon + kata + warna (tidak hanya
//! warna); yang gagal di atas, yang lulus dilipat; tab "Cakupan" selalu ada
//! supaya "lulus" tidak terbaca sebagai "part benar".
//!
//! Panel ini murni tampilan: `ducad-app` menyusun [`VerifyData`] dari
//! `VerifyReport` dan menangani [`VerifyEvent`].

use crate::theme::{
    card_frame, glass_frame, ACCENT_BLUE, ACCENT_GREEN, ACCENT_ORANGE, ACCENT_RED, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use ducad_i18n::t;
use egui::{Color32, RichText, ScrollArea, Sense, Ui, Vec2};
use egui_icons::icons::{
    ICON_CANCEL, ICON_CHECK_CIRCLE, ICON_CLOSE, ICON_CONTENT_COPY, ICON_DESCRIPTION, ICON_ERROR,
    ICON_EXPAND_LESS, ICON_EXPAND_MORE, ICON_FACT_CHECK, ICON_FOLDER_OPEN, ICON_HELP_OUTLINE,
    ICON_HOURGLASS_EMPTY, ICON_PLAY_ARROW, ICON_REFRESH, ICON_REMOVE_CIRCLE, ICON_SAVE,
    ICON_STOP, ICON_WARNING,
};

const PANEL_W: f32 = 440.0;
/// Tinggi yang disisakan untuk tombol aksi di bawah area gulir.
const ACTIONS_RESERVED: f32 = 96.0;

/// Sumber part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerifyPartSource {
    /// Model yang sedang terbuka di kanvas.
    #[default]
    OpenModel,
    /// Berkas `.step/.stp/.ducad/.ops.json` di disk.
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerdictUi {
    Pass,
    Fail,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyRowStatus {
    Pass,
    Fail,
    /// Check tidak bisa diukur (dihitung gagal).
    Error,
    /// Severity `warning` yang tidak lulus: dilaporkan, tidak menghalangi.
    Warning,
}

impl VerifyRowStatus {
    /// Urutan tampil: gagal, galat, peringatan, lulus.
    pub fn rank(self) -> u8 {
        match self {
            Self::Fail => 0,
            Self::Error => 1,
            Self::Warning => 2,
            Self::Pass => 3,
        }
    }
}

/// Satu check di laporan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VerifyRowUi {
    pub status: Option<VerifyRowStatus>,
    /// `id` check, atau jenisnya bila tanpa id.
    pub label: String,
    /// Teks alasan stabil sesuai bahasa aplikasi (`reason.id`/`reason.en`).
    pub reason: String,
    /// Pesan terukur vs harapan dari check.
    pub detail: String,
    pub measured: Option<String>,
    pub expected: Option<String>,
    pub reason_code: String,
    pub citation: Option<String>,
    pub requirement: Option<String>,
    /// Punya lokasi 3D / body di model yang terbuka.
    pub focusable: bool,
}

impl VerifyRowUi {
    pub fn status(&self) -> VerifyRowStatus {
        self.status.unwrap_or(VerifyRowStatus::Error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequirementStatusUi {
    Pass,
    Fail,
    /// Tidak ada check yang menelusur ke persyaratan ini.
    Untested,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VerifyRequirementUi {
    pub id: String,
    pub text: String,
    pub status: RequirementStatusUi,
    /// Indeks ke [`VerifyResultUi::checks`].
    pub checks: Vec<usize>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VerifyRegressionUi {
    pub body: String,
    /// Nama metrik yang sudah diterjemahkan.
    pub metric: String,
    pub baseline: String,
    pub revision: String,
    pub limit: String,
    pub violation: bool,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VerifyInputUi {
    /// Peran yang sudah diterjemahkan (part/spec/baseline).
    pub role: String,
    pub file: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VerifyCounts {
    pub pass: usize,
    pub fail: usize,
    pub error: usize,
    pub warn: usize,
    pub regression: usize,
}

impl VerifyCounts {
    /// Check yang dijalankan (lulus + gagal + galat + peringatan).
    pub fn total(&self) -> usize {
        self.pass + self.fail + self.error + self.warn
    }
}

/// Hasil satu kali verifikasi, siap tampil.
#[derive(Debug, Clone, PartialEq)]
pub struct VerifyResultUi {
    /// Naik setiap ada hasil baru (panel memilih tab awal lagi).
    pub generation: u64,
    pub verdict: VerdictUi,
    pub counts: VerifyCounts,
    pub checks: Vec<VerifyRowUi>,
    pub requirements: Vec<VerifyRequirementUi>,
    /// `None` = tanpa baseline.
    pub regression: Option<Vec<VerifyRegressionUi>>,
    pub op_changes: Vec<String>,
    pub not_checked: Vec<String>,
    pub scope: String,
    pub inputs: Vec<VerifyInputUi>,
    /// Catatan impor STEP (sistem asal, body terbuka diabaikan, faset).
    pub import_notes: Vec<String>,
    /// Galat pemuatan part (putusan `Error`).
    pub error_message: Option<String>,
    /// Model berubah sejak verifikasi ini.
    pub stale: bool,
    pub duration_s: f32,
}

/// Semua yang dibutuhkan panel untuk satu frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VerifyData {
    pub part_source: VerifyPartSource,
    /// Nama model terbuka (mis. "bracket.ducad" atau "Tanpa judul").
    pub open_model_label: String,
    /// Peringatan untuk model terbuka (mis. belum disimpan).
    pub open_model_note: Option<String>,
    pub part_file: Option<String>,
    pub spec_file: Option<String>,
    /// Ringkasan isi spec (jumlah persyaratan/check) atau galatnya.
    pub spec_note: Option<String>,
    pub spec_invalid: bool,
    pub baseline_file: Option<String>,
    /// Alasan tombol Verifikasi nonaktif; `None` = siap dijalankan.
    pub blocked_reason: Option<String>,
    /// `Some(detik)` = sedang berjalan.
    pub running: Option<f32>,
    pub result: Option<VerifyResultUi>,
    /// Pesan sesaat (laporan disimpan, disalin, galat simpan).
    pub status: Option<String>,
    /// Tombol "Buat spec dari check model" tersedia.
    pub can_draft_spec: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VerifyEvent {
    UseOpenModel,
    PickPartFile,
    PickSpec,
    /// Buat draf spec dari check desain model terbuka.
    DraftSpec,
    PickBaseline,
    ClearBaseline,
    Run,
    Cancel,
    /// Indeks ke [`VerifyResultUi::checks`].
    RowClicked(usize),
    Copy(String),
    SaveReport,
    CopySummary,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerifyTab {
    #[default]
    Requirements,
    Checks,
    Regression,
    Scope,
}

/// Keadaan tampilan yang hidup di antara frame.
#[derive(Debug, Default)]
pub struct VerifyPanel {
    pub tab: VerifyTab,
    pub show_passed: bool,
    pub show_advanced: bool,
    seen_generation: Option<u64>,
}

fn verdict_style(v: VerdictUi) -> (&'static str, Color32) {
    match v {
        VerdictUi::Pass => (ICON_CHECK_CIRCLE.codepoint, ACCENT_GREEN),
        VerdictUi::Fail => (ICON_CANCEL.codepoint, ACCENT_RED),
        VerdictUi::Error => (ICON_ERROR.codepoint, ACCENT_ORANGE),
    }
}

fn row_style(s: VerifyRowStatus) -> (&'static str, Color32) {
    match s {
        VerifyRowStatus::Pass => (ICON_CHECK_CIRCLE.codepoint, ACCENT_GREEN),
        VerifyRowStatus::Fail => (ICON_CANCEL.codepoint, ACCENT_RED),
        VerifyRowStatus::Error => (ICON_ERROR.codepoint, ACCENT_ORANGE),
        VerifyRowStatus::Warning => (ICON_WARNING.codepoint, ACCENT_ORANGE),
    }
}

fn section(ui: &mut Ui, text: String) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).strong().size(12.0).color(TEXT_SECONDARY));
}

/// Tombol dengan ikon + teks.
fn icon_button(ui: &mut Ui, icon: &str, text: String, enabled: bool) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(format!("{icon}  {text}")))
}

/// SHA-256 pendek untuk tampilan (12 karakter awal + 4 akhir).
pub fn short_sha(sha: &str) -> String {
    if sha.len() <= 20 {
        return sha.to_string();
    }
    format!("{}...{}", &sha[..12], &sha[sha.len() - 4..])
}

impl VerifyPanel {
    pub fn show(&mut self, ui: &mut Ui, data: &VerifyData) -> Option<VerifyEvent> {
        let mut event = None;
        if let Some(r) = &data.result {
            if self.seen_generation != Some(r.generation) {
                self.seen_generation = Some(r.generation);
                self.tab = initial_tab(r);
                self.show_passed = false;
            }
        }
        glass_frame().show(ui, |ui| {
            let desktop = PANEL_W.min(ui.ctx().content_rect().width() - 32.0).max(280.0);
            let width = crate::bottom_sheet::panel_width(ui, desktop);
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
            Self::header(ui, &mut event);
            ui.separator();
            self.inputs(ui, data, &mut event);
            ui.separator();
            match (&data.result, data.running) {
                (_, Some(secs)) => Self::running(ui, secs, &mut event),
                (Some(r), None) => {
                    Self::banner(ui, r, &mut event);
                    let screen_h = ui.ctx().content_rect().height();
                    let scroll_h =
                        (screen_h - ui.cursor().top() - ACTIONS_RESERVED).clamp(140.0, 560.0);
                    self.tabs(ui, r);
                    ScrollArea::vertical()
                        .id_salt("verify-body")
                        .max_height(scroll_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| match self.tab {
                            VerifyTab::Requirements => self.requirements(ui, r, &mut event),
                            VerifyTab::Checks => self.checks(ui, r, &mut event),
                            VerifyTab::Regression => Self::regression(ui, r),
                            VerifyTab::Scope => Self::scope(ui, r, &mut event),
                        });
                    ui.separator();
                    Self::actions(ui, &mut event);
                }
                (None, None) => {
                    ui.label(
                        RichText::new(t!("verify-intro"))
                            .small()
                            .color(TEXT_SECONDARY),
                    );
                }
            }
            if let Some(status) = &data.status {
                ui.separator();
                ui.label(RichText::new(status).small().color(TEXT_SECONDARY));
            }
        });
        event
    }

    fn header(ui: &mut Ui, event: &mut Option<VerifyEvent>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(ICON_FACT_CHECK.codepoint).color(ACCENT_BLUE));
            ui.label(RichText::new(t!("verify-title")).strong().color(TEXT_PRIMARY));
            ui.label(
                RichText::new(ICON_HELP_OUTLINE.codepoint)
                    .small()
                    .color(TEXT_MUTED),
            )
            .on_hover_text(t!("verify-help"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(ICON_CLOSE.codepoint)
                    .on_hover_text(t!("verify-close"))
                    .clicked()
                {
                    *event = Some(VerifyEvent::Close);
                }
            });
        });
    }

    fn inputs(&mut self, ui: &mut Ui, data: &VerifyData, event: &mut Option<VerifyEvent>) {
        let busy = data.running.is_some();
        egui::Grid::new("verify-inputs")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                // Part.
                ui.label(RichText::new(t!("verify-part")).color(TEXT_SECONDARY));
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if ui
                                .radio(
                                    data.part_source == VerifyPartSource::OpenModel,
                                    t!("verify-part-open-model"),
                                )
                                .clicked()
                            {
                                *event = Some(VerifyEvent::UseOpenModel);
                            }
                            if ui
                                .radio(
                                    data.part_source == VerifyPartSource::File,
                                    t!("verify-part-file"),
                                )
                                .clicked()
                            {
                                *event = Some(VerifyEvent::PickPartFile);
                            }
                        });
                    });
                    match data.part_source {
                        VerifyPartSource::OpenModel => {
                            ui.label(
                                RichText::new(&data.open_model_label)
                                    .small()
                                    .color(TEXT_PRIMARY),
                            );
                            if let Some(note) = &data.open_model_note {
                                ui.label(
                                    RichText::new(format!("{}  {note}", ICON_WARNING.codepoint))
                                        .small()
                                        .color(ACCENT_ORANGE),
                                );
                            }
                        }
                        VerifyPartSource::File => {
                            ui.horizontal(|ui| {
                                let name = data
                                    .part_file
                                    .clone()
                                    .unwrap_or_else(|| t!("verify-none-picked"));
                                ui.label(RichText::new(name).small().color(TEXT_PRIMARY));
                                if icon_button(
                                    ui,
                                    ICON_FOLDER_OPEN.codepoint,
                                    t!("verify-pick"),
                                    !busy,
                                )
                                .clicked()
                                {
                                    *event = Some(VerifyEvent::PickPartFile);
                                }
                            });
                        }
                    }
                });
                ui.end_row();

                // Spec.
                ui.label(RichText::new(t!("verify-spec")).color(TEXT_SECONDARY));
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        let name = data
                            .spec_file
                            .clone()
                            .unwrap_or_else(|| t!("verify-none-picked"));
                        ui.label(RichText::new(name).small().color(TEXT_PRIMARY));
                        if icon_button(ui, ICON_FOLDER_OPEN.codepoint, t!("verify-pick"), !busy)
                            .on_hover_text(t!("verify-spec-hint"))
                            .clicked()
                        {
                            *event = Some(VerifyEvent::PickSpec);
                        }
                        if data.can_draft_spec
                            && icon_button(
                                ui,
                                ICON_DESCRIPTION.codepoint,
                                t!("verify-spec-draft"),
                                !busy,
                            )
                            .on_hover_text(t!("verify-spec-draft-hint"))
                            .clicked()
                        {
                            *event = Some(VerifyEvent::DraftSpec);
                        }
                    });
                    if let Some(note) = &data.spec_note {
                        let color = if data.spec_invalid {
                            ACCENT_RED
                        } else {
                            TEXT_SECONDARY
                        };
                        ui.label(RichText::new(note).small().color(color));
                    }
                });
                ui.end_row();
            });

        // Lanjutan: baseline.
        let arrow = if self.show_advanced {
            ICON_EXPAND_LESS.codepoint
        } else {
            ICON_EXPAND_MORE.codepoint
        };
        let label = match &data.baseline_file {
            Some(b) => t!("verify-advanced-with-baseline", file = b.as_str()),
            None => t!("verify-advanced"),
        };
        if ui
            .add(
                egui::Label::new(
                    RichText::new(format!("{arrow}  {label}"))
                        .small()
                        .color(TEXT_SECONDARY),
                )
                .sense(Sense::click()),
            )
            .clicked()
        {
            self.show_advanced = !self.show_advanced;
        }
        if self.show_advanced {
            card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new(t!("verify-baseline-hint"))
                        .small()
                        .color(TEXT_MUTED),
                );
                ui.horizontal(|ui| {
                    let name = data
                        .baseline_file
                        .clone()
                        .unwrap_or_else(|| t!("verify-none-picked"));
                    ui.label(RichText::new(name).small().color(TEXT_PRIMARY));
                    if icon_button(ui, ICON_FOLDER_OPEN.codepoint, t!("verify-pick"), !busy)
                        .clicked()
                    {
                        *event = Some(VerifyEvent::PickBaseline);
                    }
                    if data.baseline_file.is_some()
                        && icon_button(
                            ui,
                            ICON_REMOVE_CIRCLE.codepoint,
                            t!("verify-baseline-clear"),
                            !busy,
                        )
                        .clicked()
                    {
                        *event = Some(VerifyEvent::ClearBaseline);
                    }
                });
            });
        }

        // Tombol utama.
        ui.add_space(2.0);
        let ready = data.blocked_reason.is_none() && !busy;
        let run_text = if data.result.as_ref().is_some_and(|r| r.stale) {
            t!("verify-run-again")
        } else {
            t!("verify-run")
        };
        let button = egui::Button::new(
            RichText::new(format!("{}  {run_text}", ICON_PLAY_ARROW.codepoint)).strong(),
        )
        .fill(if ready {
            ACCENT_BLUE
        } else {
            Color32::TRANSPARENT
        })
        .min_size(Vec2::new(ui.available_width(), 32.0));
        if ui.add_enabled(ready, button).clicked() {
            *event = Some(VerifyEvent::Run);
        }
        if let Some(why) = &data.blocked_reason {
            ui.label(RichText::new(why).small().color(TEXT_MUTED));
        }
    }

    fn running(ui: &mut Ui, secs: f32, event: &mut Option<VerifyEvent>) {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(t!("verify-running", seconds = format!("{secs:.0}")))
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, ICON_STOP.codepoint, t!("verify-cancel"), true).clicked() {
                    *event = Some(VerifyEvent::Cancel);
                }
            });
        });
        if secs >= 60.0 {
            ui.label(
                RichText::new(format!(
                    "{}  {}",
                    ICON_HOURGLASS_EMPTY.codepoint,
                    t!("verify-running-slow")
                ))
                .small()
                .color(ACCENT_ORANGE),
            );
        }
    }

    fn banner(ui: &mut Ui, r: &VerifyResultUi, event: &mut Option<VerifyEvent>) {
        let (icon, color) = verdict_style(r.verdict);
        let color = if r.stale {
            color.gamma_multiply(0.5)
        } else {
            color
        };
        let c = r.counts;
        let not_pass = c.fail + c.error;
        let (word, line) = match r.verdict {
            VerdictUi::Pass => (
                t!("verify-verdict-pass"),
                t!("verify-headline-pass", total = c.total().to_string()),
            ),
            VerdictUi::Fail => (
                t!("verify-verdict-fail"),
                if not_pass > 0 && c.regression > 0 {
                    t!(
                        "verify-headline-fail-both",
                        failed = not_pass.to_string(),
                        total = c.total().to_string(),
                        regression = c.regression.to_string()
                    )
                } else if c.regression > 0 {
                    t!("verify-headline-fail-regression", regression = c.regression.to_string())
                } else {
                    t!(
                        "verify-headline-fail",
                        failed = not_pass.to_string(),
                        total = c.total().to_string()
                    )
                },
            ),
            VerdictUi::Error => (t!("verify-verdict-error"), t!("verify-headline-error")),
        };
        egui::Frame::new()
            .fill(color.gamma_multiply(0.16))
            .stroke(egui::Stroke::new(1.0, color))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon).size(26.0).color(color));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(word).strong().size(18.0).color(color));
                        ui.label(RichText::new(line).color(TEXT_PRIMARY));
                    });
                });
                if r.verdict != VerdictUi::Error {
                    ui.label(
                        RichText::new(t!(
                            "verify-counts",
                            pass = c.pass.to_string(),
                            fail = c.fail.to_string(),
                            error = c.error.to_string(),
                            warn = c.warn.to_string()
                        ))
                        .small()
                        .color(TEXT_SECONDARY),
                    );
                }
                if let Some(msg) = &r.error_message {
                    ui.label(RichText::new(msg).small().color(TEXT_PRIMARY));
                    ui.label(
                        RichText::new(t!("verify-error-next-step"))
                            .small()
                            .color(TEXT_SECONDARY),
                    );
                }
                if let Some(part) = r.inputs.first() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{}  sha256 {}", part.file, short_sha(&part.sha256)))
                                .small()
                                .monospace()
                                .color(TEXT_MUTED),
                        );
                        if ui
                            .small_button(ICON_CONTENT_COPY.codepoint)
                            .on_hover_text(t!("verify-copy-sha"))
                            .clicked()
                        {
                            *event = Some(VerifyEvent::Copy(part.sha256.clone()));
                        }
                    });
                }
                if r.stale {
                    ui.label(
                        RichText::new(format!("{}  {}", ICON_REFRESH.codepoint, t!("verify-stale")))
                            .small()
                            .color(ACCENT_ORANGE),
                    );
                } else {
                    ui.label(
                        RichText::new(t!("verify-scope-short"))
                            .small()
                            .italics()
                            .color(TEXT_MUTED),
                    );
                }
            });
    }

    fn tabs(&mut self, ui: &mut Ui, r: &VerifyResultUi) {
        let failing_checks = r
            .checks
            .iter()
            .filter(|c| c.status() != VerifyRowStatus::Pass)
            .count();
        let reg_bad = r
            .regression
            .as_ref()
            .map(|v| v.iter().filter(|i| i.violation).count())
            .unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            let mut tab = |ui: &mut Ui, t: VerifyTab, label: String| {
                if ui.selectable_label(self.tab == t, label).clicked() {
                    self.tab = t;
                }
            };
            if !r.requirements.is_empty() {
                tab(
                    ui,
                    VerifyTab::Requirements,
                    t!("verify-tab-requirements", count = r.requirements.len().to_string()),
                );
            }
            tab(
                ui,
                VerifyTab::Checks,
                if failing_checks > 0 {
                    t!("verify-tab-checks-failing", count = failing_checks.to_string())
                } else {
                    t!("verify-tab-checks", count = r.checks.len().to_string())
                },
            );
            if r.regression.is_some() {
                tab(
                    ui,
                    VerifyTab::Regression,
                    t!("verify-tab-regression", count = reg_bad.to_string()),
                );
            }
            tab(ui, VerifyTab::Scope, t!("verify-tab-scope"));
        });
        // Tab yang tidak ada lagi untuk hasil ini.
        if (self.tab == VerifyTab::Requirements && r.requirements.is_empty())
            || (self.tab == VerifyTab::Regression && r.regression.is_none())
        {
            self.tab = VerifyTab::Checks;
        }
    }

    fn check_row(ui: &mut Ui, i: usize, row: &VerifyRowUi, event: &mut Option<VerifyEvent>) {
        let (icon, color) = row_style(row.status());
        let resp = card_frame()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(icon).color(color));
                    ui.vertical(|ui| {
                        // Judul baris = alasan yang bisa dibaca; lulus cukup label.
                        if row.status() == VerifyRowStatus::Pass {
                            ui.label(RichText::new(&row.label).color(TEXT_PRIMARY));
                            return;
                        }
                        ui.label(RichText::new(&row.reason).strong().color(TEXT_PRIMARY));
                        ui.label(RichText::new(&row.label).small().color(TEXT_SECONDARY));
                        if row.measured.is_some() || row.expected.is_some() {
                            ui.label(
                                RichText::new(t!(
                                    "verify-measured-expected",
                                    measured = row.measured.clone().unwrap_or_else(|| "-".into()),
                                    expected = row.expected.clone().unwrap_or_else(|| "-".into())
                                ))
                                .small()
                                .monospace()
                                .color(TEXT_PRIMARY),
                            );
                        }
                        if !row.detail.is_empty() {
                            ui.label(RichText::new(&row.detail).small().color(TEXT_SECONDARY));
                        }
                        if let Some(c) = &row.citation {
                            ui.label(RichText::new(c).small().italics().color(TEXT_MUTED));
                        }
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&row.reason_code)
                                    .small()
                                    .monospace()
                                    .color(color),
                            );
                            if ui
                                .small_button(ICON_CONTENT_COPY.codepoint)
                                .on_hover_text(t!("verify-copy-code"))
                                .clicked()
                            {
                                *event = Some(VerifyEvent::Copy(row.reason_code.clone()));
                            }
                            if row.focusable {
                                ui.label(
                                    RichText::new(t!("verify-click-to-show"))
                                        .small()
                                        .color(TEXT_MUTED),
                                );
                            }
                        });
                    });
                });
            })
            .response
            .interact(Sense::click());
        if row.focusable && resp.clicked() && event.is_none() {
            *event = Some(VerifyEvent::RowClicked(i));
        }
    }

    fn requirements(&mut self, ui: &mut Ui, r: &VerifyResultUi, event: &mut Option<VerifyEvent>) {
        let mut order: Vec<&VerifyRequirementUi> = r.requirements.iter().collect();
        order.sort_by_key(|q| match q.status {
            RequirementStatusUi::Fail => 0,
            RequirementStatusUi::Untested => 1,
            RequirementStatusUi::Pass => 2,
        });
        for q in order {
            let (icon, color, word) = match q.status {
                RequirementStatusUi::Pass => {
                    (ICON_CHECK_CIRCLE.codepoint, ACCENT_GREEN, t!("verify-req-pass"))
                }
                RequirementStatusUi::Fail => {
                    (ICON_CANCEL.codepoint, ACCENT_RED, t!("verify-req-fail"))
                }
                RequirementStatusUi::Untested => {
                    (ICON_HELP_OUTLINE.codepoint, ACCENT_ORANGE, t!("verify-req-untested"))
                }
            };
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(icon).color(color));
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("{}  {}", q.id, q.text))
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(RichText::new(word).small().color(color));
                });
            });
            // Check yang gagal langsung di bawah persyaratannya.
            ui.indent(("verify-req", &q.id), |ui| {
                for &i in &q.checks {
                    if let Some(row) = r.checks.get(i) {
                        if row.status() != VerifyRowStatus::Pass || self.show_passed {
                            Self::check_row(ui, i, row, event);
                        }
                    }
                }
            });
        }
        let untraced: Vec<usize> = (0..r.checks.len())
            .filter(|i| r.checks[*i].requirement.is_none())
            .collect();
        if !untraced.is_empty() {
            section(ui, t!("verify-untraced", count = untraced.len().to_string()));
            for i in untraced {
                let row = &r.checks[i];
                if row.status() != VerifyRowStatus::Pass || self.show_passed {
                    Self::check_row(ui, i, row, event);
                }
            }
        }
        self.passed_toggle(ui, r);
    }

    fn checks(&mut self, ui: &mut Ui, r: &VerifyResultUi, event: &mut Option<VerifyEvent>) {
        let mut idx: Vec<usize> = (0..r.checks.len()).collect();
        idx.sort_by_key(|&i| (r.checks[i].status().rank(), i));
        let mut any = false;
        for i in idx {
            let row = &r.checks[i];
            if row.status() == VerifyRowStatus::Pass && !self.show_passed {
                continue;
            }
            any = true;
            Self::check_row(ui, i, row, event);
        }
        if !any && r.counts.pass > 0 {
            ui.label(
                RichText::new(t!("verify-all-checks-passed"))
                    .small()
                    .color(ACCENT_GREEN),
            );
        }
        if r.checks.is_empty() {
            ui.label(RichText::new(t!("verify-no-checks")).small().color(TEXT_MUTED));
        }
        self.passed_toggle(ui, r);
    }

    fn passed_toggle(&mut self, ui: &mut Ui, r: &VerifyResultUi) {
        if r.counts.pass == 0 {
            return;
        }
        let text = if self.show_passed {
            t!("verify-hide-passed")
        } else {
            t!("verify-show-passed", count = r.counts.pass.to_string())
        };
        if ui.small_button(text).clicked() {
            self.show_passed = !self.show_passed;
        }
    }

    fn regression(ui: &mut Ui, r: &VerifyResultUi) {
        let Some(items) = &r.regression else {
            return;
        };
        if items.is_empty() {
            ui.label(
                RichText::new(t!("verify-regression-none"))
                    .small()
                    .color(ACCENT_GREEN),
            );
        }
        egui::Grid::new("verify-regression")
            .num_columns(5)
            .striped(true)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                for h in [
                    t!("verify-reg-metric"),
                    t!("verify-reg-baseline"),
                    t!("verify-reg-revision"),
                    t!("verify-reg-limit"),
                    String::new(),
                ] {
                    ui.label(RichText::new(h).small().strong().color(TEXT_SECONDARY));
                }
                ui.end_row();
                let mut sorted: Vec<&VerifyRegressionUi> = items.iter().collect();
                sorted.sort_by_key(|i| !i.violation);
                for i in sorted {
                    let (icon, color) = if i.violation {
                        (ICON_CANCEL.codepoint, ACCENT_RED)
                    } else {
                        (ICON_CHECK_CIRCLE.codepoint, ACCENT_GREEN)
                    };
                    ui.label(
                        RichText::new(format!("{} ({})", i.metric, i.body))
                            .small()
                            .color(TEXT_PRIMARY),
                    )
                    .on_hover_text(&i.message);
                    for v in [&i.baseline, &i.revision, &i.limit] {
                        ui.label(RichText::new(v).small().monospace().color(TEXT_PRIMARY));
                    }
                    ui.label(RichText::new(icon).color(color));
                    ui.end_row();
                }
            });
        if !r.op_changes.is_empty() {
            section(ui, t!("verify-op-changes"));
            for c in &r.op_changes {
                ui.label(RichText::new(c).small().monospace().color(TEXT_SECONDARY));
            }
        }
    }

    fn scope(ui: &mut Ui, r: &VerifyResultUi, event: &mut Option<VerifyEvent>) {
        ui.label(RichText::new(&r.scope).small().color(TEXT_PRIMARY));
        section(ui, t!("verify-not-checked"));
        for n in &r.not_checked {
            ui.label(
                RichText::new(format!("{}  {n}", ICON_REMOVE_CIRCLE.codepoint))
                    .small()
                    .color(TEXT_SECONDARY),
            );
        }
        if !r.import_notes.is_empty() {
            section(ui, t!("verify-import"));
            for n in &r.import_notes {
                ui.label(RichText::new(n).small().color(TEXT_SECONDARY));
            }
        }
        section(ui, t!("verify-inputs"));
        for i in &r.inputs {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}: {}", i.role, i.file))
                        .small()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new(short_sha(&i.sha256))
                        .small()
                        .monospace()
                        .color(TEXT_MUTED),
                )
                .on_hover_text(&i.sha256);
                if ui
                    .small_button(ICON_CONTENT_COPY.codepoint)
                    .on_hover_text(t!("verify-copy-sha"))
                    .clicked()
                {
                    *event = Some(VerifyEvent::Copy(i.sha256.clone()));
                }
            });
        }
        ui.label(
            RichText::new(t!("verify-duration", seconds = format!("{:.1}", r.duration_s)))
                .small()
                .color(TEXT_MUTED),
        );
    }

    fn actions(ui: &mut Ui, event: &mut Option<VerifyEvent>) {
        ui.horizontal_wrapped(|ui| {
            if icon_button(ui, ICON_SAVE.codepoint, t!("verify-save-report"), true)
                .on_hover_text(t!("verify-save-report-hint"))
                .clicked()
            {
                *event = Some(VerifyEvent::SaveReport);
            }
            if icon_button(ui, ICON_CONTENT_COPY.codepoint, t!("verify-copy-summary"), true)
                .on_hover_text(t!("verify-copy-summary-hint"))
                .clicked()
            {
                *event = Some(VerifyEvent::CopySummary);
            }
        });
    }
}

/// Tab awal untuk hasil baru: persyaratan bila ada, kecuali hanya regresi
/// yang gagal atau part tidak terbaca.
fn initial_tab(r: &VerifyResultUi) -> VerifyTab {
    let reg_bad = r
        .regression
        .as_ref()
        .is_some_and(|v| v.iter().any(|i| i.violation));
    let checks_bad = r.counts.fail + r.counts.error > 0;
    match r.verdict {
        VerdictUi::Error => VerifyTab::Scope,
        VerdictUi::Fail if reg_bad && !checks_bad => VerifyTab::Regression,
        _ if !r.requirements.is_empty() => VerifyTab::Requirements,
        _ => VerifyTab::Checks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_sha_keeps_head_and_tail() {
        let sha = "0123456789abcdef".repeat(4);
        assert_eq!(short_sha(&sha), "0123456789ab...cdef");
        assert_eq!(short_sha("abc"), "abc");
    }

    #[test]
    fn failing_rows_sort_first() {
        let mut v = [
            VerifyRowStatus::Pass,
            VerifyRowStatus::Warning,
            VerifyRowStatus::Fail,
            VerifyRowStatus::Error,
        ];
        v.sort_by_key(|s| s.rank());
        assert_eq!(
            v,
            [
                VerifyRowStatus::Fail,
                VerifyRowStatus::Error,
                VerifyRowStatus::Warning,
                VerifyRowStatus::Pass
            ]
        );
    }
}
