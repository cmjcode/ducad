//! Panel Verify di GUI: gerbang rilis `ducad.verify/1` tanpa terminal.
//!
//! Mesin dan laporannya sama dengan `ducad-cli verify`
//! (`verify::verify_bytes` + `verify::report_files`), jadi berkas yang
//! disimpan dari sini identik byte dengan `--out` untuk masukan yang sama.
//! Verifikasi berjalan di thread latar; "Batal" membuang hasilnya (impor STEP
//! belum bisa dihentikan di tengah jalan).

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use ducad_engine::verify::{self as v, NamedBytes, VerifyReport, VerifyRequest, VerifySpec};
use ducad_i18n::t;
use ducad_ui::{
    RequirementStatusUi, VerdictUi, VerifyCounts, VerifyData, VerifyEvent, VerifyInputUi,
    VerifyPanel, VerifyPartSource, VerifyRegressionUi, VerifyRequirementUi, VerifyResultUi,
    VerifyRowStatus, VerifyRowUi,
};
use serde_json::{json, Value};

use crate::app::DuCADApp;

/// Berkas masukan yang dipilih lewat dialog (juga tujuan picker iPad).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyFile {
    Part,
    Spec,
    Baseline,
}

type Outcome = Result<VerifyReport, String>;

struct VerifyJob {
    generation: u64,
    started: Instant,
    rx: mpsc::Receiver<Outcome>,
    from_open_model: bool,
    model_signature: u64,
}

/// Hasil terakhir beserta konteksnya.
struct VerifyDone {
    report: VerifyReport,
    value: Value,
    generation: u64,
    duration_s: f32,
    from_open_model: bool,
    model_signature: u64,
}

/// Keadaan panel Verify milik `DuCADApp`.
#[derive(Default)]
pub struct VerifyState {
    pub panel_open: bool,
    pub panel: VerifyPanel,
    pub source: VerifyPartSource,
    pub part_path: Option<PathBuf>,
    pub spec_path: Option<PathBuf>,
    /// Ringkasan spec (`Ok`) atau galat parse (`Err`) untuk `spec_path`.
    spec_check: Option<Result<String, String>>,
    pub baseline_path: Option<PathBuf>,
    job: Option<VerifyJob>,
    generation: u64,
    done: Option<VerifyDone>,
    /// Peringatan model terbuka dari verifikasi terakhir.
    open_model_note: Option<String>,
    status: Option<String>,
}

impl VerifyState {
    pub fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("part")
        .to_string()
}

fn read_named(p: &Path) -> Result<NamedBytes, String> {
    let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(NamedBytes {
        name: file_name(p),
        bytes,
    })
}

fn is_id() -> bool {
    ducad_i18n::current_language() == ducad_i18n::Language::Id
}

/// Pilih teks `{en, id}` sesuai bahasa aplikasi.
fn lang_text(v: &Value) -> String {
    let key = if is_id() { "id" } else { "en" };
    v.get(key)
        .or_else(|| v.get("en"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// Angka dibulatkan 4 desimal tanpa nol ekor.
pub fn fmt_num(x: f64) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// Nilai terukur/harapan/batas yang bisa dibaca: angka rapi, larik angka
/// sebagai `60 x 40 x 8`, objek sebagai `kunci: nilai`.
pub fn fmt_value(v: &Value) -> String {
    match v {
        Value::Null => "-".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.as_f64().map(fmt_num).unwrap_or_else(|| n.to_string()),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.is_empty() => "-".into(),
        Value::Array(a) if a.iter().all(Value::is_number) => a
            .iter()
            .map(fmt_value)
            .collect::<Vec<_>>()
            .join(" x "),
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(fmt_value).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| format!("{k}: {}", fmt_value(v)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn opt_value(v: &Value) -> Option<String> {
    (!v.is_null()).then(|| fmt_value(v))
}

/// Ringkasan spec untuk baris di bawah pemilih berkas.
pub fn spec_summary(text: &str) -> Result<String, String> {
    let spec = VerifySpec::parse(text).map_err(|e| e.message)?;
    Ok(t!(
        "verify-spec-summary",
        requirements = spec.requirements.len().to_string(),
        checks = spec.checks.len().to_string(),
        packs = spec.rule_packs.len().to_string()
    ))
}

fn row_status(c: &Value) -> VerifyRowStatus {
    match (
        c["status"].as_str().unwrap_or(""),
        c["severity"].as_str().unwrap_or("error"),
    ) {
        ("pass", _) => VerifyRowStatus::Pass,
        (_, "warning") => VerifyRowStatus::Warning,
        ("fail", _) => VerifyRowStatus::Fail,
        _ => VerifyRowStatus::Error,
    }
}

fn import_notes(import: &Value) -> Vec<String> {
    if import.is_null() {
        return Vec::new();
    }
    let s = |k: &str| import[k].as_str().unwrap_or("").to_string();
    let names = |k: &str| {
        import[k]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    let system = if s("system").is_empty() {
        "?".to_string()
    } else {
        s("system")
    };
    let mut out = vec![t!(
        "verify-import-system",
        system = system,
        schema = s("schema"),
        solids = import["solids"].as_u64().unwrap_or(0).to_string()
    )];
    let ignored = names("ignored_open_bodies");
    if !ignored.is_empty() {
        out.push(t!("verify-import-ignored", names = ignored));
    }
    let faceted = names("faceted");
    if !faceted.is_empty() {
        out.push(t!("verify-import-faceted", names = faceted));
    }
    for w in import["warnings"].as_array().into_iter().flatten() {
        if let Some(w) = w.as_str() {
            out.push(t!("verify-import-warning", text = w));
        }
    }
    out
}

/// Nama metrik regresi yang bisa dibaca; metrik baru tampil apa adanya.
fn metric_label(metric: &str) -> String {
    match metric {
        "volume" => t!("verify-metric-volume"),
        "bbox" => t!("verify-metric-bbox"),
        "center_of_mass" => t!("verify-metric-center_of_mass"),
        "holes" => t!("verify-metric-holes"),
        "body_added" => t!("verify-metric-body_added"),
        "body_removed" => t!("verify-metric-body_removed"),
        other => other.to_string(),
    }
}

/// Data tampilan dari laporan JSON (`ducad.verify-report/1`). Fungsi murni:
/// diuji tanpa GUI.
pub fn result_ui(
    r: &Value,
    generation: u64,
    duration_s: f32,
    focusable: bool,
    stale: bool,
) -> VerifyResultUi {
    let checks: Vec<VerifyRowUi> = r["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| VerifyRowUi {
            status: Some(row_status(c)),
            label: c["id"]
                .as_str()
                .or_else(|| c["kind"].as_str())
                .unwrap_or("?")
                .to_string(),
            reason: lang_text(&c["reason"]),
            detail: c["message"].as_str().unwrap_or("").to_string(),
            measured: opt_value(&c["measured"]),
            expected: opt_value(&c["expected"]),
            reason_code: c["reason_code"].as_str().unwrap_or("").to_string(),
            citation: c["citation"].as_str().map(str::to_string),
            requirement: c["requirement"].as_str().map(str::to_string),
            focusable: focusable && (!c["location"].is_null() || !c["body"].is_null()),
        })
        .collect();
    let requirements = r["requirements"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| {
            let id = q["id"].as_str().unwrap_or("").to_string();
            VerifyRequirementUi {
                status: match q["status"].as_str() {
                    Some("pass") => RequirementStatusUi::Pass,
                    Some("fail") => RequirementStatusUi::Fail,
                    _ => RequirementStatusUi::Untested,
                },
                text: q["text"].as_str().unwrap_or("").to_string(),
                checks: checks
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.requirement.as_deref() == Some(id.as_str()))
                    .map(|(i, _)| i)
                    .collect(),
                id,
            }
        })
        .collect();
    let n = |k: &str| r["summary"][k].as_u64().unwrap_or(0) as usize;
    let regression = r.get("regression").filter(|x| !x.is_null()).map(|reg| {
        reg["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| {
                let metric = i["metric"].as_str().unwrap_or("");
                VerifyRegressionUi {
                    body: i["body"].as_str().unwrap_or("").to_string(),
                    metric: metric_label(metric),
                    baseline: fmt_value(&i["baseline"]),
                    revision: fmt_value(&i["revision"]),
                    limit: fmt_value(&i["limit"]),
                    violation: i["violation"].as_bool().unwrap_or(false),
                    message: i["message"].as_str().unwrap_or("").to_string(),
                }
            })
            .collect()
    });
    VerifyResultUi {
        generation,
        verdict: match r["verdict"].as_str() {
            Some("pass") => VerdictUi::Pass,
            Some("fail") => VerdictUi::Fail,
            _ => VerdictUi::Error,
        },
        counts: VerifyCounts {
            pass: n("pass"),
            fail: n("fail"),
            error: n("error"),
            warn: n("warn"),
            regression: n("regression"),
        },
        checks,
        requirements,
        regression,
        op_changes: r["regression"]["op_changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        not_checked: r["not_checked"]
            .as_array()
            .into_iter()
            .flatten()
            .map(lang_text)
            .collect(),
        scope: lang_text(&r["scope"]),
        inputs: r["inputs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| VerifyInputUi {
                role: match i["role"].as_str() {
                    Some("spec") => t!("verify-role-spec"),
                    Some("baseline") => t!("verify-role-baseline"),
                    _ => t!("verify-role-part"),
                },
                file: i["file"].as_str().unwrap_or("").to_string(),
                sha256: i["sha256"].as_str().unwrap_or("").to_string(),
            })
            .collect(),
        import_notes: import_notes(&r["part"]["import"]),
        error_message: r["error"]["message"].as_str().map(str::to_string),
        stale,
        duration_s,
    }
}

/// Draf spec dari check desain model + persyaratan brief. Persyaratan yang
/// dirujuk check tetapi tidak ada di brief ditambahkan dengan teks = id
/// supaya spec tetap sah.
pub fn draft_spec(design: &ducad_engine::DesignDoc) -> Option<Value> {
    if design.checks.is_empty() {
        return None;
    }
    let mut requirements: Vec<Value> = design
        .brief
        .as_ref()
        .map(|b| {
            b.requirements
                .iter()
                .map(|r| json!({ "id": r.id, "text": r.text }))
                .collect()
        })
        .unwrap_or_default();
    for c in &design.checks {
        if let Some(id) = &c.requirement {
            if !requirements.iter().any(|r| r["id"] == id.as_str()) {
                requirements.push(json!({ "id": id, "text": id }));
            }
        }
    }
    let mut spec = json!({
        "schema": v::SPEC_SCHEMA,
        "units": "mm",
        "checks": design.checks,
    });
    if !requirements.is_empty() {
        spec["requirements"] = Value::Array(requirements);
    }
    if let Some(p) = design.brief.as_ref().and_then(|b| b.process) {
        if let Ok(Value::String(s)) = serde_json::to_value(p) {
            spec["process"] = Value::String(s);
        }
    }
    Some(spec)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

impl DuCADApp {
    pub fn toggle_verify_panel(&mut self) {
        self.verify.panel_open = !self.verify.panel_open;
        // Panel kiri atas menempati sudut yang sama.
        if self.verify.panel_open {
            self.sim.panel_open = false;
            self.industry.panel_open = false;
            self.review.panel_open = false;
        }
    }

    /// Isi `.ducad` model terbuka di memori, persis yang ditulis "Simpan".
    fn open_model_bytes(&mut self) -> Result<(NamedBytes, Option<String>), String> {
        let bytes = self.native_json().map_err(|e| format!("{e:#}"))?.into_bytes();
        let Some(path) = self.current_file_path.clone() else {
            let named = NamedBytes {
                name: "model.ducad".into(),
                bytes,
            };
            return Ok((named, Some(t!("verify-model-unsaved"))));
        };
        // Sama dengan berkas di disk: laporan cocok dengan berkasnya.
        let same = std::fs::read(&path).is_ok_and(|disk| disk == bytes);
        let note = (!same).then(|| t!("verify-model-unsaved"));
        Ok((
            NamedBytes {
                name: file_name(&path),
                bytes,
            },
            note,
        ))
    }

    /// Hasil picker (desktop langsung, iPad lewat `mobile::poll_open`).
    pub fn set_verify_path(&mut self, which: VerifyFile, path: PathBuf) {
        match which {
            VerifyFile::Part => {
                self.verify.source = VerifyPartSource::File;
                self.verify.part_path = Some(path);
            }
            VerifyFile::Spec => {
                self.verify.spec_check = Some(
                    std::fs::read(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|b| spec_summary(&String::from_utf8_lossy(&b))),
                );
                self.verify.spec_path = Some(path);
            }
            VerifyFile::Baseline => self.verify.baseline_path = Some(path),
        }
        self.verify.status = None;
    }

    fn pick_verify_file(&mut self, which: VerifyFile) {
        let (filter, exts): (&str, &[&str]) = match which {
            VerifyFile::Spec => ("Verify spec (*.verify.json)", &["json"]),
            _ => ("STEP / DuCAD / OpFile", &["step", "stp", "ducad", "json"]),
        };
        let purpose = match which {
            VerifyFile::Part => crate::mobile::OpenPurpose::VerifyPart,
            VerifyFile::Spec => crate::mobile::OpenPurpose::VerifySpec,
            VerifyFile::Baseline => crate::mobile::OpenPurpose::VerifyBaseline,
        };
        if let Some(p) = self.request_open(purpose, filter, exts) {
            self.set_verify_path(which, p);
        }
    }

    fn verify_request(&mut self) -> Result<(VerifyRequest, Option<String>), String> {
        let spec_path = self
            .verify
            .spec_path
            .clone()
            .ok_or_else(|| t!("verify-blocked-no-spec"))?;
        let spec = read_named(&spec_path)?;
        // Spec dibaca ulang: perubahan berkas sejak dipilih ikut terpakai.
        self.verify.spec_check = Some(spec_summary(&String::from_utf8_lossy(&spec.bytes)));
        let (part, note) = match self.verify.source {
            VerifyPartSource::OpenModel => self.open_model_bytes()?,
            VerifyPartSource::File => {
                let p = self
                    .verify
                    .part_path
                    .clone()
                    .ok_or_else(|| t!("verify-blocked-no-part"))?;
                (read_named(&p)?, None)
            }
        };
        let baseline = match &self.verify.baseline_path {
            Some(p) => Some(read_named(p)?),
            None => None,
        };
        Ok((
            VerifyRequest {
                part,
                spec,
                baseline,
            },
            note,
        ))
    }

    /// Jalankan verifikasi di thread latar.
    pub fn start_verify(&mut self, ctx: &egui::Context) {
        if self.verify.job.is_some() {
            return;
        }
        let (req, note) = match self.verify_request() {
            Ok(x) => x,
            Err(e) => {
                self.verify.status = Some(t!("verify-status-failed", error = e));
                return;
            }
        };
        self.verify.open_model_note = note;
        self.verify.status = None;
        self.verify.generation += 1;
        let generation = self.verify.generation;
        let from_open_model = self.verify.source == VerifyPartSource::OpenModel;
        let (tx, rx) = mpsc::channel::<Outcome>();
        let repaint = ctx.clone();
        let work = move || {
            let out = std::panic::catch_unwind(|| v::verify_bytes(&req).map_err(|e| e.message))
                .unwrap_or_else(|_| Err("panic".to_string()));
            let _ = tx.send(out);
            repaint.request_repaint();
        };
        if let Err(e) = std::thread::Builder::new()
            .name("ducad-verify".into())
            .spawn(work)
        {
            self.verify.status = Some(t!("verify-status-failed", error = e.to_string()));
            return;
        }
        self.verify.job = Some(VerifyJob {
            generation,
            started: Instant::now(),
            rx,
            from_open_model,
            model_signature: self.checks_signature(),
        });
    }

    /// Dipanggil tiap frame: ambil hasil dari thread latar.
    pub fn refresh_verify(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.verify.job else {
            return;
        };
        match job.rx.try_recv() {
            Ok(outcome) => {
                let Some(job) = self.verify.job.take() else {
                    return;
                };
                let duration_s = job.started.elapsed().as_secs_f32();
                match outcome {
                    Ok(report) => {
                        let value = serde_json::to_value(&report).unwrap_or(Value::Null);
                        self.verify.done = Some(VerifyDone {
                            report,
                            value,
                            generation: job.generation,
                            duration_s,
                            from_open_model: job.from_open_model,
                            model_signature: job.model_signature,
                        });
                    }
                    Err(e) => self.verify.status = Some(t!("verify-status-failed", error = e)),
                }
            }
            // Penghitung detik di panel.
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(500))
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.verify.job = None;
                self.verify.status = Some(t!("verify-status-failed", error = "worker"));
            }
        }
    }

    pub fn verify_panel_data(&self) -> VerifyData {
        let s = &self.verify;
        let running = s.job.as_ref().map(|j| j.started.elapsed().as_secs_f32());
        let spec_invalid = matches!(s.spec_check, Some(Err(_)));
        let blocked_reason = if running.is_some() {
            None
        } else if s.source == VerifyPartSource::OpenModel && self.model.doc.bodies.is_empty() {
            Some(t!("verify-blocked-empty-model"))
        } else if s.source == VerifyPartSource::File && s.part_path.is_none() {
            Some(t!("verify-blocked-no-part"))
        } else if s.spec_path.is_none() {
            Some(t!("verify-blocked-no-spec"))
        } else if spec_invalid {
            Some(t!("verify-blocked-bad-spec"))
        } else {
            None
        };
        let open_model_note = if self.current_file_path.is_none() {
            Some(t!("verify-model-unsaved"))
        } else {
            s.open_model_note.clone()
        };
        let result = s.done.as_ref().map(|d| {
            let stale = d.from_open_model && d.model_signature != self.checks_signature();
            result_ui(&d.value, d.generation, d.duration_s, d.from_open_model, stale)
        });
        VerifyData {
            part_source: s.source,
            open_model_label: self
                .current_file_path
                .as_deref()
                .map(file_name)
                .unwrap_or_else(|| t!("verify-model-untitled")),
            open_model_note,
            part_file: s.part_path.as_deref().map(file_name),
            spec_file: s.spec_path.as_deref().map(file_name),
            spec_note: s.spec_check.as_ref().map(|r| match r {
                Ok(summary) => summary.clone(),
                Err(e) => t!("verify-spec-invalid", error = e.as_str()),
            }),
            spec_invalid,
            baseline_file: s.baseline_path.as_deref().map(file_name),
            blocked_reason,
            running,
            result,
            status: s.status.clone(),
            can_draft_spec: self.design_doc().is_some_and(|d| !d.checks.is_empty()),
        }
    }

    pub fn handle_verify_event(&mut self, ev: VerifyEvent, ctx: &egui::Context) {
        match ev {
            VerifyEvent::UseOpenModel => self.verify.source = VerifyPartSource::OpenModel,
            VerifyEvent::PickPartFile => {
                self.verify.source = VerifyPartSource::File;
                self.pick_verify_file(VerifyFile::Part);
            }
            VerifyEvent::PickSpec => self.pick_verify_file(VerifyFile::Spec),
            VerifyEvent::PickBaseline => self.pick_verify_file(VerifyFile::Baseline),
            VerifyEvent::ClearBaseline => self.verify.baseline_path = None,
            VerifyEvent::DraftSpec => self.save_draft_spec(),
            VerifyEvent::Run => self.start_verify(ctx),
            VerifyEvent::Cancel => {
                // Thread dibiarkan selesai; hasilnya tidak diterima lagi.
                self.verify.job = None;
                self.verify.status = Some(t!("verify-status-cancelled"));
            }
            VerifyEvent::RowClicked(i) => self.focus_verify_row(i),
            VerifyEvent::Copy(text) => {
                ctx.copy_text(text);
                self.verify.status = Some(t!("verify-status-copied"));
            }
            VerifyEvent::CopySummary => {
                if let Some(d) = &self.verify.done {
                    ctx.copy_text(v::report_markdown(&d.value));
                    self.verify.status = Some(t!("verify-status-copied"));
                }
            }
            VerifyEvent::SaveReport => self.save_verify_report(),
            VerifyEvent::Close => self.verify.panel_open = false,
        }
    }

    /// Tulis `verify-report.json` dan `.md` di sebelahnya.
    fn save_verify_report(&mut self) {
        let Some(done) = &self.verify.done else {
            return;
        };
        let files = v::report_files(&done.report).map_err(|e| e.message);
        let Some(path) = self.pick_save_path("JSON", &["json"], "verify-report.json") else {
            return;
        };
        let result = files.and_then(|(json, md)| {
            write_file(&path, json.as_bytes())?;
            write_file(&path.with_extension("md"), md.as_bytes())
        });
        let dir = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.verify.status = Some(match result {
            Ok(()) => t!("verify-status-saved", dir = dir),
            Err(e) => t!("verify-status-save-failed", error = e),
        });
    }

    fn save_draft_spec(&mut self) {
        let Some(spec) = self.design_doc().as_ref().and_then(draft_spec) else {
            self.verify.status = Some(t!("verify-status-draft-empty"));
            return;
        };
        let default = self
            .current_file_path
            .as_deref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(|s| format!("{s}.verify.json"))
            .unwrap_or_else(|| "part.verify.json".into());
        let Some(path) = self.pick_save_path("Verify spec", &["json"], &default) else {
            return;
        };
        let text = serde_json::to_string_pretty(&spec).unwrap_or_default() + "\n";
        match write_file(&path, text.as_bytes()) {
            Ok(()) => {
                self.set_verify_path(VerifyFile::Spec, path.clone());
                self.verify.status =
                    Some(t!("verify-status-draft-saved", file = file_name(&path)));
            }
            Err(e) => self.verify.status = Some(t!("verify-status-save-failed", error = e)),
        }
    }

    /// Klik baris: pilih body terkait dan arahkan kamera ke lokasi check.
    fn focus_verify_row(&mut self, i: usize) {
        let Some(d) = &self.verify.done else {
            return;
        };
        if !d.from_open_model {
            self.verify.status = Some(t!("verify-focus-other-part"));
            return;
        }
        let c = &d.value["checks"][i];
        let body = c["body"].as_str().map(str::to_string);
        let loc = c["location"].as_array().and_then(|a| {
            let f = |k: usize| a.get(k).and_then(Value::as_f64);
            Some([f(0)?, f(1)?, f(2)?])
        });
        if let Some(name) = body {
            if let Some((id, _)) = self.model.doc.bodies.iter().find(|(_, b)| b.name == name) {
                self.selected_bodies.clear();
                self.selected_bodies.insert(id);
            }
        }
        if let Some(p) = loc {
            self.camera.target = glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC_OK: &str = r#"{"schema":"ducad.verify/1",
        "requirements":[{"id":"R1","text":"satu body"},{"id":"R2","text":"empat lubang"}],
        "checks":[{"id":"satu","requirement":"R1","check":"body_count","expect":1},
                  {"id":"lubang","requirement":"R2","check":"hole_count","body":"*","diameter":5.5,"expect":4}]}"#;
    const SPEC_WRONG_HOLES: &str = r#"{"schema":"ducad.verify/1",
        "requirements":[{"id":"R2","text":"tiga lubang"}],
        "checks":[{"id":"lubang","requirement":"R2","check":"hole_count","body":"*","diameter":5.5,"expect":3}]}"#;

    fn plate() -> NamedBytes {
        NamedBytes {
            name: "plate.ops.json".into(),
            bytes: ducad_engine::ops::EXAMPLE_PLATE.as_bytes().to_vec(),
        }
    }

    fn spec(text: &str) -> NamedBytes {
        NamedBytes {
            name: "plate.verify.json".into(),
            bytes: text.as_bytes().to_vec(),
        }
    }

    fn ui_of(part: NamedBytes, spec_text: &str) -> VerifyResultUi {
        let r = v::verify_bytes(&VerifyRequest {
            part,
            spec: spec(spec_text),
            baseline: None,
        })
        .unwrap();
        result_ui(&serde_json::to_value(&r).unwrap(), 1, 0.5, true, false)
    }

    #[test]
    fn number_formatting_is_readable() {
        assert_eq!(fmt_num(60.0), "60");
        assert_eq!(fmt_num(6.60000001), "6.6");
        assert_eq!(fmt_num(-0.00001), "0");
        assert_eq!(fmt_value(&json!([60.0, 40.0, 8.0])), "60 x 40 x 8");
        assert_eq!(fmt_value(&Value::Null), "-");
        assert_eq!(fmt_value(&json!({"min": 2})), "min: 2");
    }

    #[test]
    fn passing_part_maps_to_pass_with_traced_requirements() {
        let r = ui_of(plate(), SPEC_OK);
        assert_eq!(r.verdict, VerdictUi::Pass, "{:?}", r.checks);
        assert_eq!(r.requirements.len(), 2);
        assert!(r
            .requirements
            .iter()
            .all(|q| q.status == RequirementStatusUi::Pass && !q.checks.is_empty()));
        assert!(!r.not_checked.is_empty());
        assert!(!r.scope.is_empty());
        assert_eq!(r.inputs[0].file, "plate.ops.json");
        assert_eq!(r.inputs[0].sha256.len(), 64);
    }

    #[test]
    fn wrong_hole_count_fails_with_reason_code_and_numbers() {
        let r = ui_of(plate(), SPEC_WRONG_HOLES);
        assert_eq!(r.verdict, VerdictUi::Fail);
        let row = r
            .checks
            .iter()
            .find(|c| c.label == "lubang")
            .expect("baris lubang");
        assert_eq!(row.status(), VerifyRowStatus::Fail);
        assert_eq!(row.reason_code, "HOLE_COUNT_MISMATCH");
        assert!(!row.reason.is_empty());
        assert_eq!(row.measured.as_deref(), Some("4"));
        assert!(row.expected.as_deref().is_some_and(|e| e.contains('3')), "{:?}", row.expected);
        assert_eq!(r.requirements[0].status, RequirementStatusUi::Fail);
        assert_eq!(r.requirements[0].checks.len(), 1);
    }

    #[test]
    fn broken_step_is_error_never_pass() {
        let r = ui_of(
            NamedBytes {
                name: "rusak.step".into(),
                bytes: b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"
                    .to_vec(),
            },
            SPEC_OK,
        );
        assert_eq!(r.verdict, VerdictUi::Error);
        assert!(r.error_message.is_some());
        assert!(r.checks.is_empty());
    }

    #[test]
    fn draft_spec_is_valid_and_carries_brief_requirements() {
        let mut design = ducad_engine::DesignDoc::default();
        assert!(draft_spec(&design).is_none(), "tanpa check tidak ada draf");
        design.checks = serde_json::from_str(
            r#"[{"check":"body_count","expect":1,"requirement":"R1"},
                {"check":"hole_count","body":"*","diameter":5.5,"expect":3,"requirement":"R9"}]"#,
        )
        .unwrap();
        design.brief = Some(
            serde_json::from_value(json!({
                "title": "Pelat",
                "function": "uji",
                "requirements": [{"id": "R1", "text": "satu body"}]
            }))
            .unwrap(),
        );
        let spec = draft_spec(&design).unwrap();
        let text = serde_json::to_string(&spec).unwrap();
        let parsed = VerifySpec::parse(&text).expect("draf harus spec yang sah");
        assert_eq!(parsed.requirements.len(), 2, "R1 dari brief + R9 dari check");
        assert_eq!(parsed.checks.len(), 2);
    }

    fn app_with_plate() -> DuCADApp {
        let mut app = DuCADApp::new_for_test();
        let f: ducad_engine::ops::OpFile =
            serde_json::from_str(ducad_engine::ops::EXAMPLE_PLATE).unwrap();
        let mut s = ducad_engine::Session::new();
        assert!(s.set_params(f.params).unwrap().committed);
        assert!(s.run(f.ops, false).committed);
        let (_, geo) = s.body("plate").unwrap();
        let id = app.model.doc.add_body("plate");
        let shape = ducad_kernel::clone_shape(&geo.shape).unwrap();
        app.model
            .geometry
            .insert(id, crate::model::BodyGeometry::from_shape(shape));
        app.design = serde_json::to_value(s.design()).ok();
        app
    }

    fn wait(app: &mut DuCADApp, ctx: &egui::Context) {
        let deadline = Instant::now() + std::time::Duration::from_secs(120);
        while app.verify.is_running() && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.refresh_verify(ctx);
        }
        assert!(!app.verify.is_running(), "verifikasi tidak selesai");
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ducad-verify-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn file_part_verifies_in_background() {
        let d = tmp("file");
        let part = d.join("plate.ops.json");
        std::fs::write(&part, ducad_engine::ops::EXAMPLE_PLATE).unwrap();
        let spec_path = d.join("plate.verify.json");
        std::fs::write(&spec_path, SPEC_WRONG_HOLES).unwrap();

        let mut app = DuCADApp::new_for_test();
        let ctx = egui::Context::default();
        assert_eq!(
            app.verify_panel_data().blocked_reason,
            Some(t!("verify-blocked-empty-model"))
        );
        app.set_verify_path(VerifyFile::Part, part);
        assert_eq!(
            app.verify_panel_data().blocked_reason,
            Some(t!("verify-blocked-no-spec"))
        );
        app.set_verify_path(VerifyFile::Spec, spec_path);
        let data = app.verify_panel_data();
        assert!(data.blocked_reason.is_none(), "{:?}", data.blocked_reason);
        assert!(!data.spec_invalid);

        app.handle_verify_event(VerifyEvent::Run, &ctx);
        assert!(app.verify_panel_data().running.is_some());
        wait(&mut app, &ctx);
        let r = app.verify_panel_data().result.expect("ada hasil");
        assert_eq!(r.verdict, VerdictUi::Fail, "{:?}", r.error_message);
        assert!(!r.stale, "berkas di disk tidak pernah basi karena model");
        assert!(
            r.checks.iter().all(|c| !c.focusable),
            "baris dari berkas lain tidak bisa difokuskan di model"
        );
    }

    #[test]
    fn open_model_result_goes_stale_on_edit() {
        let mut app = app_with_plate();
        let ctx = egui::Context::default();
        assert!(
            app.verify_panel_data().open_model_note.is_some(),
            "model belum disimpan diperingatkan"
        );
        let d = tmp("open");
        let spec_path = d.join("plate.verify.json");
        std::fs::write(&spec_path, SPEC_OK).unwrap();
        app.set_verify_path(VerifyFile::Spec, spec_path);
        app.handle_verify_event(VerifyEvent::Run, &ctx);
        wait(&mut app, &ctx);
        let r = app.verify_panel_data().result.expect("ada hasil");
        assert_ne!(r.verdict, VerdictUi::Error, "{:?}", r.error_message);
        assert!(!r.stale);
        app.model.doc.add_body("tambahan");
        assert!(app.verify_panel_data().result.unwrap().stale);
    }

    #[test]
    fn invalid_spec_blocks_run_and_cancel_discards() {
        let d = tmp("cancel");
        let bad = d.join("bad.verify.json");
        std::fs::write(&bad, r#"{"schema":"ducad.verify/1"}"#).unwrap();
        let mut app = app_with_plate();
        app.set_verify_path(VerifyFile::Spec, bad);
        let data = app.verify_panel_data();
        assert!(data.spec_invalid);
        assert_eq!(data.blocked_reason, Some(t!("verify-blocked-bad-spec")));

        let good = d.join("good.verify.json");
        std::fs::write(&good, SPEC_OK).unwrap();
        app.set_verify_path(VerifyFile::Spec, good);
        let ctx = egui::Context::default();
        app.handle_verify_event(VerifyEvent::Run, &ctx);
        app.handle_verify_event(VerifyEvent::Cancel, &ctx);
        assert!(!app.verify.is_running());
        app.refresh_verify(&ctx);
        assert!(app.verify_panel_data().result.is_none(), "hasil batal dibuang");
    }
}
