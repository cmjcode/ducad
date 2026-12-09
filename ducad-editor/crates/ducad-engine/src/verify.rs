//! Gerbang verifikasi (PLAN_GERBANG_VERIFIKASI): part masuk dari mana saja
//! (`.ducad`, OpFile, atau STEP dari CAD lain), spec niat yang terpisah dari
//! part, keluar laporan berversi yang bisa dibaca mesin.
//!
//! Aturan yang tidak boleh dilanggar:
//! - Sesuatu yang tidak bisa diukur berstatus `error`, tidak pernah `pass`.
//! - Laporan menyebut apa yang TIDAK diperiksa.
//! - Keluaran deterministik: tanpa tanggal, tanpa path absolut, urutan tetap.
//!
//! Modul ini tidak menyentuh berkas. Hash masukan dan tanda tangan dibuat
//! pemanggil (CLI), supaya mesin tetap bisa dipakai MCP dan server.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::check::{
    expand_rule_pack, rule_pack, BodySel, Check, CheckItem, CheckResult, CheckStatus, RulePackRef,
    Severity,
};
use crate::error::{OpError, OpErrorCode, OpResult};
use crate::inspect::round4;
use crate::session::Session;

/// Nilai field `schema` spec yang diterima.
pub const SPEC_SCHEMA: &str = "ducad.verify/1";
/// Nilai field `schema` laporan.
pub const REPORT_SCHEMA: &str = "ducad.verify-report/1";

/// Kalimat lingkup yang selalu ada di laporan.
pub const SCOPE_EN: &str = "This report lists which checks ran on the input files with the \
SHA-256 digests shown, and their results. It is not a guarantee that the part is correct or fit \
for purpose; anything not listed under checks was not verified.";
pub const SCOPE_ID: &str = "Laporan ini mencatat check apa saja yang dijalankan pada berkas \
masukan dengan SHA-256 di atas, beserta hasilnya. Laporan ini bukan jaminan bahwa part benar \
atau layak pakai; apa pun yang tidak tercantum di daftar check tidak diverifikasi.";

// ---------------------------------------------------------------------
// Spec.
// ---------------------------------------------------------------------

fn mm() -> String {
    "mm".to_string()
}

/// Spec verifikasi (`*.verify.json`): niat desain yang ditulis manusia atau
/// perencana, terpisah dari part dan dari generator geometrinya.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifySpec {
    /// Must be `"ducad.verify/1"`.
    pub schema: String,
    /// Length unit of every number in the spec. Only `"mm"` is supported.
    #[serde(default = "mm")]
    pub units: String,
    /// Free-form manufacturing process label (`cnc`, `fdm`, `injection`, …), reported as-is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    /// Requirements the checks trace to (`CheckItem.requirement`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requirements: Vec<SpecRequirement>,
    /// Rule packs expanded into checks (`"dfm-cnc"` or `{"pack": …, "vars": {…}}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_packs: Vec<RulePackRef>,
    /// Explicit checks, same format as `design.checks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckItem>,
    /// Limits for comparing the part against a baseline (`--baseline`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regression: Option<RegressionPolicy>,
}

/// One requirement of the spec.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecRequirement {
    pub id: String,
    pub text: String,
}

fn yes() -> bool {
    true
}
fn default_volume_pct() -> Option<f64> {
    Some(0.5)
}
fn default_bbox_mm() -> Option<f64> {
    Some(0.05)
}

/// How far a revision may drift from its baseline before the gate fails. A limit left out
/// takes its default; set it to `null` to skip that comparison.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegressionPolicy {
    /// Largest volume change per body, percent (default 0.5).
    #[serde(default = "default_volume_pct")]
    pub volume_pct: Option<f64>,
    /// Largest change of each bounding-box size and corner, mm (default 0.05).
    #[serde(default = "default_bbox_mm")]
    pub bbox_mm: Option<f64>,
    /// Largest center-of-mass shift, mm (default: not compared).
    #[serde(default)]
    pub center_of_mass_mm: Option<f64>,
    /// The hole inventory (count per diameter, 0.01 mm) must be unchanged (default true).
    #[serde(default = "yes")]
    pub holes: bool,
    /// Bodies that appear only in the revision are allowed (default false).
    #[serde(default)]
    pub allow_added_bodies: bool,
    /// Bodies missing from the revision are allowed (default false).
    #[serde(default)]
    pub allow_removed_bodies: bool,
}

impl Default for RegressionPolicy {
    fn default() -> Self {
        Self {
            volume_pct: default_volume_pct(),
            bbox_mm: default_bbox_mm(),
            center_of_mass_mm: None,
            holes: true,
            allow_added_bodies: false,
            allow_removed_bodies: false,
        }
    }
}

impl VerifySpec {
    /// Baca dan validasi teks JSON spec.
    pub fn parse(text: &str) -> OpResult<Self> {
        let spec: VerifySpec = serde_json::from_str(text)
            .map_err(|e| OpError::invalid(format!("verify spec is not valid: {e}")))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> OpResult<()> {
        if self.schema != SPEC_SCHEMA {
            return Err(OpError::invalid(format!(
                "verify spec schema '{}' is not supported (expected '{SPEC_SCHEMA}')",
                self.schema
            )));
        }
        if self.units != "mm" {
            return Err(OpError::invalid(format!(
                "verify spec units '{}' are not supported (only \"mm\")",
                self.units
            )));
        }
        if self.checks.is_empty() && self.rule_packs.is_empty() && self.regression.is_none() {
            return Err(OpError::invalid(
                "verify spec has nothing to verify: add checks, rule_packs, or regression",
            ));
        }
        let mut ids = std::collections::BTreeSet::new();
        for c in &self.checks {
            if let Some(id) = &c.id {
                if !ids.insert(id.clone()) {
                    return Err(OpError::invalid(format!("duplicate check id '{id}'")));
                }
            }
        }
        let known: std::collections::BTreeSet<&str> =
            self.requirements.iter().map(|r| r.id.as_str()).collect();
        if known.len() != self.requirements.len() {
            return Err(OpError::invalid("duplicate requirement id"));
        }
        for c in &self.checks {
            if let Some(r) = &c.requirement {
                if !known.is_empty() && !known.contains(r.as_str()) {
                    return Err(OpError::invalid(format!(
                        "check traces to unknown requirement '{r}'"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Check eksplisit + hasil pengembangan paket aturan, urut tetap.
    pub fn expanded_checks(&self) -> OpResult<Vec<CheckItem>> {
        let mut out = self.checks.clone();
        for p in &self.rule_packs {
            out.extend(expand_rule_pack(p)?);
        }
        Ok(out)
    }
}

/// JSON Schema spec (`ducad-cli schema --verify-spec`).
pub fn spec_json_schema() -> Value {
    serde_json::to_value(schemars::schema_for!(VerifySpec)).unwrap_or(Value::Null)
}

// ---------------------------------------------------------------------
// Muat part STEP.
// ---------------------------------------------------------------------

/// Apa yang terjadi saat STEP dibaca.
#[derive(Debug, Clone, Default, Serialize)]
pub struct StepImportInfo {
    pub schema: String,
    pub system: String,
    /// Peringatan pembaca STEP, apa adanya.
    pub warnings: Vec<String>,
    /// Solid tertutup yang dipakai sebagai body part.
    pub solids: usize,
    /// Body permukaan terbuka (geometri konstruksi) yang tidak dihitung sebagai part.
    pub ignored_open_bodies: Vec<String>,
    /// Body faset (mesh), bukan B-rep eksak: ukuran hanya perkiraan.
    pub faceted: Vec<String>,
}

/// Ubah label STEP menjadi nama body yang bisa dirujuk spec:
/// huruf kecil, `[a-z0-9_]`, maksimal 32 karakter, diawali huruf.
pub fn body_name_from_label(label: &str) -> Option<String> {
    let mut s: String = label
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    let s = s.trim_matches('_').to_string();
    if s.is_empty() {
        return None;
    }
    let s = if s.starts_with(|c: char| c.is_ascii_digit()) {
        format!("b_{s}")
    } else {
        s
    };
    Some(s.chars().take(32).collect())
}

/// Baca teks STEP menjadi sesi tanpa oplog. Solid tidak digabung; body
/// permukaan terbuka diabaikan (dicatat) kecuali hanya itu yang ada.
pub fn session_from_step(text: &str) -> OpResult<(Session, StepImportInfo)> {
    let imp = ducad_kernel::KernelShape::step_bodies(text)
        .map_err(|e| OpError::kernel("Import STEP", e))?;
    let mut info = StepImportInfo {
        schema: imp.schema.trim().to_string(),
        system: imp.system.trim().to_string(),
        warnings: imp.warnings,
        ..StepImportInfo::default()
    };
    // Urutan berkas lalu volume menurun: deterministik untuk berkas yang sama.
    let mut solids: Vec<(String, ducad_kernel::KernelShape, bool, bool, f64)> = imp
        .solids
        .into_iter()
        .map(|s| {
            let sheet = s.shape.is_sheet();
            let v = s.shape.volume().abs();
            (s.name, s.shape, s.faceted, sheet, v)
        })
        .collect();
    if solids.is_empty() {
        return Err(OpError::new(
            OpErrorCode::EmptyResult,
            "STEP file contains no solid",
        ));
    }
    let all_open = solids.iter().all(|s| s.3);
    let mut keep: Vec<(String, ducad_kernel::KernelShape, bool, f64)> = Vec::new();
    for (label, shape, faceted, sheet, v) in solids.drain(..) {
        if sheet && !all_open {
            info.ignored_open_bodies.push(if label.trim().is_empty() {
                "(unnamed)".into()
            } else {
                label
            });
            continue;
        }
        keep.push((label, shape, faceted, v));
    }
    keep.sort_by(|a, b| b.3.total_cmp(&a.3));
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    let mut bodies = Vec::with_capacity(keep.len());
    for (i, (label, shape, faceted, _)) in keep.into_iter().enumerate() {
        let base = body_name_from_label(&label).unwrap_or_else(|| format!("body_{}", i + 1));
        let n = used.entry(base.clone()).or_insert(0);
        *n += 1;
        let name = if *n == 1 {
            base
        } else {
            format!("{}_{}", base.chars().take(28).collect::<String>(), n)
        };
        if faceted {
            info.faceted.push(name.clone());
        }
        bodies.push((name, shape));
    }
    info.solids = bodies.len();
    let s = Session::from_foreign_bodies(bodies)?;
    Ok((s, info))
}

// ---------------------------------------------------------------------
// Kode alasan.
// ---------------------------------------------------------------------

/// Kode alasan mesin yang stabil untuk hasil check. Kode yang sudah terbit
/// tidak boleh diganti maknanya (dijaga tes `reason_codes_are_stable`).
pub fn reason_code(kind: &str, status: CheckStatus) -> &'static str {
    match status {
        CheckStatus::Pass => return "OK",
        CheckStatus::Error => return "NOT_EVALUATED",
        CheckStatus::Fail => {}
    }
    match kind {
        "valid" => "INVALID_BREP",
        "body_count" => "BODY_COUNT_MISMATCH",
        "volume" => "VOLUME_OUT_OF_RANGE",
        "bbox_size" => "BBOX_SIZE_MISMATCH",
        "bbox_max" => "BBOX_TOO_LARGE",
        "mass" => "MASS_OUT_OF_RANGE",
        "min_wall" => "WALL_TOO_THIN",
        "hole_count" => "HOLE_COUNT_MISMATCH",
        "clearance" => "CLEARANCE_TOO_SMALL",
        "no_interference" => "INTERFERENCE",
        "center_of_mass" => "CENTER_OF_MASS_OFFSET",
        "moment_of_inertia" => "INERTIA_OUT_OF_RANGE",
        "max_stress" => "STRESS_TOO_HIGH",
        "max_displacement" => "DISPLACEMENT_TOO_HIGH",
        "min_safety_factor" => "SAFETY_FACTOR_TOO_LOW",
        "min_natural_frequency" => "FREQUENCY_TOO_LOW",
        "min_buckling_factor" => "BUCKLING_FACTOR_TOO_LOW",
        "max_temperature" => "TEMPERATURE_TOO_HIGH",
        "min_bend_radius" => "BEND_RADIUS_TOO_SMALL",
        "min_flange_length" => "FLANGE_TOO_SHORT",
        "tolerance_stackup" => "STACKUP_TOO_LARGE",
        "hole_depth_ratio" => "HOLE_TOO_DEEP",
        "hole_web" => "HOLE_WEB_TOO_THIN",
        "min_draft_angle" => "DRAFT_INSUFFICIENT",
        "max_overhang" => "OVERHANG_TOO_LARGE",
        "min_internal_radius" => "INTERNAL_RADIUS_TOO_SMALL",
        "thread_engagement" => "THREAD_ENGAGEMENT_SHORT",
        "fit" => "FIT_OUT_OF_RANGE",
        "general_tolerance" => "TOLERANCE_CLASS_UNACHIEVABLE",
        "hole_at" => "HOLE_MISSING_OR_MISPLACED",
        "hole_pattern" => "HOLE_PATTERN_MISMATCH",
        "feature_distance" => "FEATURE_DISTANCE_OUT_OF_TOLERANCE",
        "planar_face_at" => "FACE_MISSING",
        "symmetry" => "ASYMMETRIC",
        IMPORT_COMPLETE => "IMPORT_INCOMPLETE",
        IMPORT_EXACT => "IMPORT_FACETED",
        _ => "CHECK_FAILED",
    }
}

/// Jenis check sintetis: semua face/solid di STEP terbaca.
pub const IMPORT_COMPLETE: &str = "import_complete";
/// Jenis check sintetis: geometri B-rep eksak (bukan faset).
pub const IMPORT_EXACT: &str = "import_exact";

/// Kalimat singkat dwibahasa untuk sebuah kode alasan.
#[derive(Debug, Clone, Serialize)]
pub struct Reason {
    pub en: &'static str,
    pub id: &'static str,
}

/// Teks kode alasan. Kode tak dikenal → teks umum.
pub fn reason_text(code: &str) -> Reason {
    let (en, id) = match code {
        "OK" => ("Passed.", "Lulus."),
        "NOT_EVALUATED" => (
            "Could not be measured; treated as not passed.",
            "Tidak bisa diukur; dihitung tidak lulus.",
        ),
        "INVALID_BREP" => (
            "The solid geometry is not valid.",
            "Geometri solid tidak valid.",
        ),
        "BODY_COUNT_MISMATCH" => ("Wrong number of bodies.", "Jumlah body salah."),
        "VOLUME_OUT_OF_RANGE" => (
            "Volume is outside the allowed range.",
            "Volume di luar rentang.",
        ),
        "BBOX_SIZE_MISMATCH" => (
            "Overall size does not match.",
            "Ukuran keseluruhan tidak sesuai.",
        ),
        "BBOX_TOO_LARGE" => (
            "Part is larger than allowed.",
            "Part lebih besar dari batas.",
        ),
        "MASS_OUT_OF_RANGE" => (
            "Mass is outside the allowed range.",
            "Massa di luar rentang.",
        ),
        "WALL_TOO_THIN" => (
            "A wall is thinner than the minimum.",
            "Ada dinding lebih tipis dari minimum.",
        ),
        "HOLE_COUNT_MISMATCH" => (
            "Wrong number of holes of that diameter.",
            "Jumlah lubang berdiameter itu salah.",
        ),
        "CLEARANCE_TOO_SMALL" => ("Clearance is below the minimum.", "Celah di bawah minimum."),
        "INTERFERENCE" => ("Bodies overlap.", "Body saling bertumpuk."),
        "CENTER_OF_MASS_OFFSET" => (
            "Center of mass is out of position.",
            "Pusat massa bergeser.",
        ),
        "INERTIA_OUT_OF_RANGE" => (
            "Moment of inertia is out of range.",
            "Momen inersia di luar rentang.",
        ),
        "STRESS_TOO_HIGH" => ("Stress exceeds the limit.", "Tegangan melebihi batas."),
        "DISPLACEMENT_TOO_HIGH" => (
            "Displacement exceeds the limit.",
            "Perpindahan melebihi batas.",
        ),
        "SAFETY_FACTOR_TOO_LOW" => (
            "Safety factor is too low.",
            "Faktor keamanan terlalu rendah.",
        ),
        "FREQUENCY_TOO_LOW" => (
            "Natural frequency is too low.",
            "Frekuensi alami terlalu rendah.",
        ),
        "BUCKLING_FACTOR_TOO_LOW" => (
            "Buckling factor is too low.",
            "Faktor tekuk terlalu rendah.",
        ),
        "TEMPERATURE_TOO_HIGH" => ("Temperature exceeds the limit.", "Suhu melebihi batas."),
        "BEND_RADIUS_TOO_SMALL" => ("A bend radius is too small.", "Radius tekuk terlalu kecil."),
        "FLANGE_TOO_SHORT" => ("A flange is too short.", "Flens terlalu pendek."),
        "STACKUP_TOO_LARGE" => (
            "Tolerance stack-up is too large.",
            "Akumulasi toleransi terlalu besar.",
        ),
        "HOLE_TOO_DEEP" => (
            "A hole is too deep for its diameter.",
            "Lubang terlalu dalam untuk diameternya.",
        ),
        "HOLE_WEB_TOO_THIN" => (
            "Too little material around a hole.",
            "Material di sekitar lubang terlalu sedikit.",
        ),
        "DRAFT_INSUFFICIENT" => ("A face lacks draft.", "Ada face tanpa sudut draft cukup."),
        "OVERHANG_TOO_LARGE" => (
            "Too much unsupported overhang.",
            "Overhang tanpa penyangga terlalu luas.",
        ),
        "INTERNAL_RADIUS_TOO_SMALL" => (
            "An internal corner is too sharp to mill.",
            "Sudut dalam terlalu tajam untuk difrais.",
        ),
        "THREAD_ENGAGEMENT_SHORT" => ("A thread is too short.", "Ulir terlalu pendek."),
        "FIT_OUT_OF_RANGE" => (
            "The fit is outside the required range.",
            "Suaian di luar rentang.",
        ),
        "TOLERANCE_CLASS_UNACHIEVABLE" => (
            "The process cannot hold that tolerance class.",
            "Proses tidak bisa memenuhi kelas toleransi itu.",
        ),
        "HOLE_MISSING_OR_MISPLACED" => (
            "A required hole is missing, misplaced, or not through/blind as required.",
            "Lubang yang diminta hilang, bergeser, atau tembus/buntunya salah.",
        ),
        "HOLE_PATTERN_MISMATCH" => (
            "The hole pattern does not match.",
            "Pola lubang tidak sesuai.",
        ),
        "FEATURE_DISTANCE_OUT_OF_TOLERANCE" => (
            "A feature distance is out of tolerance.",
            "Jarak antar-fitur di luar toleransi.",
        ),
        "FACE_MISSING" => (
            "A required flat face is missing.",
            "Face datar yang diminta tidak ada.",
        ),
        "ASYMMETRIC" => ("The part is not symmetric.", "Part tidak simetris."),
        "IMPORT_INCOMPLETE" => (
            "Part of the STEP file could not be read; results would be incomplete.",
            "Sebagian berkas STEP tidak terbaca; hasil tidak lengkap.",
        ),
        "IMPORT_FACETED" => (
            "Geometry is faceted, not exact; measurements are approximate.",
            "Geometri berupa faset, bukan eksak; ukuran hanya perkiraan.",
        ),
        "REGRESSION" => (
            "The revision drifted from its baseline beyond the policy.",
            "Revisi bergeser dari baseline melebihi kebijakan.",
        ),
        _ => ("Check failed.", "Check gagal."),
    };
    Reason { en, id }
}

// ---------------------------------------------------------------------
// Laporan.
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    /// Part tidak bisa dimuat; tidak ada yang diverifikasi.
    Error,
}

/// SHA-256 satu berkas masukan.
#[derive(Debug, Clone, Serialize)]
pub struct InputDigest {
    /// `part` | `spec` | `baseline`.
    pub role: &'static str,
    /// Nama berkas saja (tanpa folder) supaya laporan tidak bergantung mesin.
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineInfo {
    pub name: &'static str,
    pub version: &'static str,
}

fn engine_info() -> EngineInfo {
    EngineInfo {
        name: "ducad-engine",
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct BodyInfo {
    pub name: String,
    pub valid: bool,
    pub volume_mm3: f64,
    pub bbox: Option<[[f64; 3]; 2]>,
    pub faces: usize,
    /// Jumlah lubang per diameter (dibulatkan 0.01 mm).
    pub holes: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PartInfo {
    /// `ducad` | `ops` | `step`.
    pub format: &'static str,
    pub bodies: Vec<BodyInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import: Option<StepImportInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PackInfo {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyCheck {
    #[serde(flatten)]
    pub result: CheckResult,
    pub reason_code: &'static str,
    pub reason: Reason,
}

#[derive(Debug, Clone, Serialize)]
pub struct RequirementStatus {
    pub id: String,
    pub text: String,
    /// `pass` | `fail` | `untested`.
    pub status: &'static str,
    pub checks: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Counts {
    pub pass: usize,
    pub fail: usize,
    pub error: usize,
    /// Check ber-severity warning yang tidak lulus (tidak menghalangi).
    pub warn: usize,
    /// Pelanggaran kebijakan regresi.
    pub regression: usize,
}

/// Satu pelanggaran atau catatan regresi.
#[derive(Debug, Clone, Serialize)]
pub struct RegressionItem {
    pub body: String,
    /// `volume` | `bbox` | `center_of_mass` | `holes` | `body_added` | `body_removed`.
    pub metric: &'static str,
    pub baseline: Value,
    pub revision: Value,
    pub limit: Value,
    /// `true` = melanggar kebijakan.
    pub violation: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegressionReport {
    pub policy: RegressionPolicy,
    pub items: Vec<RegressionItem>,
    /// Perubahan op/param bila kedua part punya oplog (dari `diff`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub op_changes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotChecked {
    pub code: &'static str,
    pub en: &'static str,
    pub id: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Scope {
    pub en: &'static str,
    pub id: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    pub schema: &'static str,
    pub verdict: Verdict,
    pub engine: EngineInfo,
    pub inputs: Vec<InputDigest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<PartInfo>,
    pub rule_packs: Vec<PackInfo>,
    pub summary: Counts,
    pub checks: Vec<VerifyCheck>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub requirements: Vec<RequirementStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regression: Option<RegressionReport>,
    pub not_checked: Vec<NotChecked>,
    /// Galat pemuatan part (verdict `error`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
    pub scope: Scope,
}

impl VerifyReport {
    /// Laporan untuk part yang gagal dimuat: verdict `error`, tanpa check.
    pub fn load_failed(inputs: Vec<InputDigest>, err: &OpError) -> Self {
        Self {
            schema: REPORT_SCHEMA,
            verdict: Verdict::Error,
            engine: engine_info(),
            inputs,
            process: None,
            part: None,
            rule_packs: Vec::new(),
            summary: Counts::default(),
            checks: Vec::new(),
            requirements: Vec::new(),
            regression: None,
            not_checked: not_checked_all(),
            error: serde_json::to_value(err).ok(),
            scope: Scope {
                en: SCOPE_EN,
                id: SCOPE_ID,
            },
        }
    }

    /// Apakah gerbang harus menolak (kode keluar 3).
    pub fn is_blocking(&self) -> bool {
        self.verdict != Verdict::Pass
    }
}

fn not_checked_all() -> Vec<NotChecked> {
    vec![
        NotChecked {
            code: "UNLISTED_FEATURES",
            en: "Features, dimensions and tolerances not named by a check.",
            id: "Fitur, dimensi, dan toleransi yang tidak disebut check mana pun.",
        },
        NotChecked {
            code: "DRAWING_PMI",
            en: "Drawing annotations and PMI/GD&T in the file.",
            id: "Anotasi gambar dan PMI/GD&T di dalam berkas.",
        },
        NotChecked {
            code: "MATERIAL_FINISH",
            en: "Material grade, heat treatment, surface finish and coating.",
            id: "Mutu material, perlakuan panas, kekasaran, dan pelapisan permukaan.",
        },
    ]
}

/// Masukan `run_verify`.
pub struct VerifyInput<'a> {
    pub part: &'a mut Session,
    /// `ducad` | `ops` | `step`.
    pub format: &'static str,
    pub import: Option<StepImportInfo>,
    pub baseline: Option<&'a Session>,
    pub inputs: Vec<InputDigest>,
}

fn hole_inventory(shape: &ducad_kernel::KernelShape) -> BTreeMap<String, usize> {
    let faces = ducad_kernel::enumerate_faces(shape);
    let mut m = BTreeMap::new();
    for h in crate::check::dfm::holes(&faces) {
        *m.entry(format!("{:.2}", 2.0 * h.radius)).or_insert(0) += 1;
    }
    m
}

fn bbox_of(shape: &ducad_kernel::KernelShape) -> Option<[[f64; 3]; 2]> {
    shape
        .bounding_box()
        .map(|(a, b)| [a.map(round4), b.map(round4)])
}

/// Ringkasan geometri semua body, urut nama.
pub fn body_infos(s: &Session) -> Vec<BodyInfo> {
    let m = s.model();
    let mut v: Vec<BodyInfo> = m
        .doc
        .bodies
        .iter()
        .filter_map(|(id, b)| {
            let g = m.geometry.get(id)?;
            Some(BodyInfo {
                name: b.name.clone(),
                valid: g.shape.is_valid(),
                volume_mm3: round4(g.shape.volume().abs()),
                bbox: bbox_of(&g.shape),
                faces: ducad_kernel::enumerate_faces(&g.shape).len(),
                holes: hole_inventory(&g.shape),
            })
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

fn uses_studies(checks: &[CheckItem]) -> bool {
    checks.iter().any(|c| {
        matches!(
            c.check,
            Check::MaxStress { .. }
                | Check::MaxDisplacement { .. }
                | Check::MinSafetyFactor { .. }
                | Check::MinNaturalFrequency { .. }
                | Check::MinBucklingFactor { .. }
                | Check::MaxTemperature { .. }
        )
    })
}

fn synthetic(
    index: usize,
    kind: &'static str,
    pass: bool,
    severity: Severity,
    measured: Value,
    message: String,
) -> CheckResult {
    CheckResult {
        index,
        id: Some(format!("verify/{kind}")),
        kind,
        status: if pass {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        measured,
        expected: Value::Null,
        message,
        location: None,
        body: None,
        requirement: None,
        citation: None,
        severity,
        rule: None,
    }
}

/// Jalankan gerbang verifikasi. `Err` hanya untuk spec yang tidak bisa
/// dipakai (mis. paket aturan tak dikenal), bukan untuk part yang gagal.
pub fn run_verify(spec: &VerifySpec, input: VerifyInput) -> OpResult<VerifyReport> {
    spec.validate()?;
    let VerifyInput {
        part,
        format,
        import,
        baseline,
        inputs,
    } = input;
    let explicit = spec.expanded_checks()?;
    if uses_studies(&explicit) {
        part.refresh_studies();
    }

    // Check bawaan selalu jalan lebih dulu: semua body valid.
    let mut items: Vec<CheckItem> = vec![CheckItem {
        id: Some("verify/valid".into()),
        ..CheckItem::plain(Check::Valid {
            bodies: BodySel::One("*".into()),
        })
    }];
    items.extend(explicit);
    let mut results = part.run_checks(Some(&items)).results;

    if let Some(imp) = &import {
        let base = results.len();
        let lost: Vec<&String> = imp
            .warnings
            .iter()
            .filter(|w| !w.contains("imported as an open body"))
            .collect();
        results.push(synthetic(
            base,
            IMPORT_COMPLETE,
            lost.is_empty(),
            Severity::Error,
            json!({ "warnings": lost }),
            if lost.is_empty() {
                format!(
                    "STEP terbaca lengkap: {} solid{}",
                    imp.solids,
                    if imp.ignored_open_bodies.is_empty() {
                        String::new()
                    } else {
                        format!(
                            ", {} body permukaan terbuka diabaikan",
                            imp.ignored_open_bodies.len()
                        )
                    }
                )
            } else {
                format!("{} bagian STEP tidak terbaca", lost.len())
            },
        ));
        results.push(synthetic(
            base + 1,
            IMPORT_EXACT,
            imp.faceted.is_empty(),
            Severity::Warning,
            json!({ "faceted_bodies": imp.faceted }),
            if imp.faceted.is_empty() {
                "geometri B-rep eksak".into()
            } else {
                format!("{} body berupa faset", imp.faceted.len())
            },
        ));
    }

    let mut counts = Counts::default();
    let checks: Vec<VerifyCheck> = results
        .into_iter()
        .map(|r| {
            match (r.status, r.severity) {
                (CheckStatus::Pass, _) => counts.pass += 1,
                (_, Severity::Warning) => counts.warn += 1,
                (CheckStatus::Fail, _) => counts.fail += 1,
                (CheckStatus::Error, _) => counts.error += 1,
            }
            let code = reason_code(r.kind, r.status);
            VerifyCheck {
                reason: reason_text(code),
                reason_code: code,
                result: r,
            }
        })
        .collect();

    let regression = match (baseline, &spec.regression) {
        (Some(b), policy) => {
            let policy = policy.clone().unwrap_or_default();
            Some(regression(b, part, &policy))
        }
        (None, _) => None,
    };
    if let Some(r) = &regression {
        counts.regression = r.items.iter().filter(|i| i.violation).count();
    }

    let requirements = spec
        .requirements
        .iter()
        .map(|req| {
            let mine: Vec<&VerifyCheck> = checks
                .iter()
                .filter(|c| c.result.requirement.as_deref() == Some(req.id.as_str()))
                .collect();
            let status = if mine.is_empty() {
                "untested"
            } else if mine.iter().all(|c| {
                c.result.status == CheckStatus::Pass || c.result.severity == Severity::Warning
            }) {
                "pass"
            } else {
                "fail"
            };
            RequirementStatus {
                id: req.id.clone(),
                text: req.text.clone(),
                status,
                checks: mine
                    .iter()
                    .map(|c| {
                        c.result
                            .id
                            .clone()
                            .unwrap_or_else(|| c.result.kind.to_string())
                    })
                    .collect(),
            }
        })
        .collect();

    let mut packs: Vec<PackInfo> = spec
        .rule_packs
        .iter()
        .filter_map(|r| rule_pack(&r.pack))
        .map(|p| PackInfo {
            id: p.id,
            version: p.version,
        })
        .collect();
    packs.sort_by(|a, b| a.id.cmp(&b.id));
    packs.dedup_by(|a, b| a.id == b.id);

    let blocking = counts.fail + counts.error + counts.regression > 0;
    Ok(VerifyReport {
        schema: REPORT_SCHEMA,
        verdict: if blocking {
            Verdict::Fail
        } else {
            Verdict::Pass
        },
        engine: engine_info(),
        inputs,
        process: spec.process.clone(),
        part: Some(PartInfo {
            format,
            bodies: body_infos(part),
            import,
        }),
        rule_packs: packs,
        summary: counts,
        checks,
        requirements,
        regression,
        not_checked: not_checked_all(),
        error: None,
        scope: Scope {
            en: SCOPE_EN,
            id: SCOPE_ID,
        },
    })
}

// ---------------------------------------------------------------------
// Regresi.
// ---------------------------------------------------------------------

struct Measure {
    volume: f64,
    bbox: Option<[[f64; 3]; 2]>,
    com: [f64; 3],
    holes: BTreeMap<String, usize>,
}

fn measures(s: &Session) -> BTreeMap<String, Measure> {
    let m = s.model();
    m.doc
        .bodies
        .iter()
        .filter_map(|(id, b)| {
            let g = m.geometry.get(id)?;
            Some((
                b.name.clone(),
                Measure {
                    volume: g.shape.volume().abs(),
                    bbox: bbox_of(&g.shape),
                    com: g.shape.mass_properties().centroid,
                    holes: hole_inventory(&g.shape),
                },
            ))
        })
        .collect()
}

fn max_abs_delta(a: &[[f64; 3]; 2], b: &[[f64; 3]; 2]) -> f64 {
    let mut d = 0.0_f64;
    for i in 0..2 {
        for k in 0..3 {
            d = d.max((a[i][k] - b[i][k]).abs());
        }
    }
    d
}

/// Bandingkan `rev` dengan `base` menurut `policy`. Body dicocokkan lewat nama.
pub fn regression(base: &Session, rev: &Session, policy: &RegressionPolicy) -> RegressionReport {
    let (mb, mr) = (measures(base), measures(rev));
    let mut items = Vec::new();
    for (name, b) in &mb {
        let Some(r) = mr.get(name) else {
            items.push(RegressionItem {
                body: name.clone(),
                metric: "body_removed",
                baseline: json!(round4(b.volume)),
                revision: Value::Null,
                limit: json!({ "allow_removed_bodies": policy.allow_removed_bodies }),
                violation: !policy.allow_removed_bodies,
                message: format!("body '{name}' hilang di revisi"),
            });
            continue;
        };
        if let Some(lim) = policy.volume_pct {
            let pct = if b.volume > 1e-9 {
                100.0 * (r.volume - b.volume) / b.volume
            } else {
                0.0
            };
            items.push(RegressionItem {
                body: name.clone(),
                metric: "volume",
                baseline: json!(round4(b.volume)),
                revision: json!(round4(r.volume)),
                limit: json!({ "volume_pct": lim }),
                violation: pct.abs() > lim,
                message: format!("volume berubah {pct:+.4}% (batas ±{lim}%)"),
            });
        }
        if let (Some(lim), Some(bb), Some(rb)) = (policy.bbox_mm, b.bbox, r.bbox) {
            let d = max_abs_delta(&bb, &rb);
            items.push(RegressionItem {
                body: name.clone(),
                metric: "bbox",
                baseline: json!(bb),
                revision: json!(rb),
                limit: json!({ "bbox_mm": lim }),
                violation: d > lim,
                message: format!("sudut kotak pembatas bergeser hingga {d:.4} mm (batas {lim})"),
            });
        }
        if let Some(lim) = policy.center_of_mass_mm {
            let d = ((r.com[0] - b.com[0]).powi(2)
                + (r.com[1] - b.com[1]).powi(2)
                + (r.com[2] - b.com[2]).powi(2))
            .sqrt();
            items.push(RegressionItem {
                body: name.clone(),
                metric: "center_of_mass",
                baseline: json!(b.com.map(round4)),
                revision: json!(r.com.map(round4)),
                limit: json!({ "center_of_mass_mm": lim }),
                violation: d > lim,
                message: format!("pusat massa bergeser {d:.4} mm (batas {lim})"),
            });
        }
        if policy.holes {
            let same = b.holes == r.holes;
            items.push(RegressionItem {
                body: name.clone(),
                metric: "holes",
                baseline: json!(b.holes),
                revision: json!(r.holes),
                limit: json!({ "holes": "unchanged" }),
                violation: !same,
                message: if same {
                    "inventaris lubang sama".into()
                } else {
                    "inventaris lubang (jumlah per diameter) berubah".into()
                },
            });
        }
    }
    for (name, r) in &mr {
        if !mb.contains_key(name) {
            items.push(RegressionItem {
                body: name.clone(),
                metric: "body_added",
                baseline: Value::Null,
                revision: json!(round4(r.volume)),
                limit: json!({ "allow_added_bodies": policy.allow_added_bodies }),
                violation: !policy.allow_added_bodies,
                message: format!("body '{name}' baru di revisi"),
            });
        }
    }
    let (d, _) = crate::diff::diff(base, rev, false);
    let mut op_changes: Vec<String> = d
        .params
        .iter()
        .map(|p| format!("param {}: {:?} -> {:?}", p.name, p.old, p.new))
        .collect();
    op_changes.extend(d.ops.iter().map(|c| match c {
        crate::diff::OpChange::Added { index, op } => {
            format!("+ op #{index} {} ({})", op.id(), op.kind())
        }
        crate::diff::OpChange::Removed { index, op } => {
            format!("- op #{index} {} ({})", op.id(), op.kind())
        }
        crate::diff::OpChange::Changed { id, fields } => format!(
            "~ op {id}: {}",
            fields
                .iter()
                .map(|f| format!("{} {} -> {}", f.path, f.old, f.new))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        crate::diff::OpChange::Reordered { id, from, to } => format!("op {id}: #{from} -> #{to}"),
    }));
    RegressionReport {
        policy: policy.clone(),
        items,
        op_changes,
    }
}

/// Putar ulang OpFile (`*.ops.json`) menjadi sesi. `Err` = part rusak
/// (parameter, op, atau konfigurasi gagal), bukan salah pakai.
pub fn session_from_op_file(file: crate::ops::OpFile) -> OpResult<Session> {
    let mut s = Session::new();
    if let Some(e) = s.set_params(file.params)?.error {
        return Err(e);
    }
    s.install_file_data(
        file.checks,
        &file.rule_packs,
        file.drawings,
        file.brief,
        file.package,
    )?;
    if let Some(e) = s.run(file.ops, false).error {
        return Err(e);
    }
    let applied =
        s.apply_configuration_specs(&file.configurations, file.active_configuration.as_deref())?;
    if let Some(e) = applied.and_then(|r| r.error) {
        return Err(e);
    }
    Ok(s)
}

/// Part yang sudah dimuat: sesi (atau error muat), format, info impor STEP.
pub type LoadedPart = (OpResult<Session>, &'static str, Option<StepImportInfo>);

/// Muat part dari isi berkas; jenis ditentukan dari nama berkas
/// (`.step`/`.stp`, `*.json` = OpFile, selain itu `.ducad`). Dipakai MCP dan
/// server; CLI memakai jalur sendiri yang membedakan salah pakai (exit 2).
pub fn load_part(file_name: &str, bytes: &[u8]) -> LoadedPart {
    let lower = file_name.to_ascii_lowercase();
    let text = String::from_utf8_lossy(bytes);
    if lower.ends_with(".step") || lower.ends_with(".stp") {
        return match session_from_step(&text) {
            Ok((s, info)) => (Ok(s), "step", Some(info)),
            Err(e) => (Err(e), "step", None),
        };
    }
    if lower.ends_with(".json") {
        let res = serde_json::from_str::<crate::ops::OpFile>(&text)
            .map_err(|e| OpError::invalid(format!("{file_name} is not a valid OpFile: {e}")))
            .and_then(session_from_op_file);
        return (res, "ops", None);
    }
    (Session::from_json_strict(&text), "ducad", None)
}

/// Jalankan gerbang pada part yang sudah dimuat. Part atau baseline yang
/// gagal dimuat menjadi laporan `error` (tidak pernah `Err`); `Err` hanya
/// untuk spec yang tidak bisa dijalankan. CLI dan GUI memakai fungsi ini
/// supaya laporannya identik byte untuk masukan yang sama.
pub fn verify_loaded(
    spec: &VerifySpec,
    part: LoadedPart,
    baseline: Option<OpResult<Session>>,
    inputs: Vec<InputDigest>,
) -> OpResult<VerifyReport> {
    let (loaded, format, import) = part;
    let mut session = match loaded {
        Ok(s) => s,
        Err(e) => return Ok(VerifyReport::load_failed(inputs, &e)),
    };
    let baseline = match baseline {
        None => None,
        Some(Ok(s)) => Some(s),
        Some(Err(mut e)) => {
            e.message = format!("baseline: {}", e.message);
            return Ok(VerifyReport::load_failed(inputs, &e));
        }
    };
    run_verify(
        spec,
        VerifyInput {
            part: &mut session,
            format,
            import,
            baseline: baseline.as_ref(),
            inputs,
        },
    )
}

/// Satu berkas masukan berupa nama (tanpa folder) dan isinya.
#[derive(Debug, Clone)]
pub struct NamedBytes {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Permintaan verifikasi dari isi berkas (GUI, layanan): tanpa akses disk.
#[derive(Debug, Clone)]
pub struct VerifyRequest {
    pub part: NamedBytes,
    pub spec: NamedBytes,
    pub baseline: Option<NamedBytes>,
}

/// Verifikasi dari isi berkas, urutan sidik sama dengan `ducad-cli verify`
/// (part, spec, baseline). `Err` = spec tidak sah.
pub fn verify_bytes(req: &VerifyRequest) -> OpResult<VerifyReport> {
    let spec = VerifySpec::parse(&String::from_utf8_lossy(&req.spec.bytes))?;
    let mut inputs = vec![
        input_digest("part", req.part.name.clone(), &req.part.bytes),
        input_digest("spec", req.spec.name.clone(), &req.spec.bytes),
    ];
    if let Some(b) = &req.baseline {
        inputs.push(input_digest("baseline", b.name.clone(), &b.bytes));
    }
    let part = load_part(&req.part.name, &req.part.bytes);
    let baseline = req
        .baseline
        .as_ref()
        .map(|b| load_part(&b.name, &b.bytes).0);
    verify_loaded(&spec, part, baseline, inputs)
}

/// Isi `verify-report.json` dan `verify-report.md` persis seperti yang
/// ditulis `ducad-cli verify --out` (JSON rapi + baris baru di akhir).
pub fn report_files(report: &VerifyReport) -> OpResult<(String, String)> {
    let value =
        serde_json::to_value(report).map_err(|e| OpError::invalid(e.to_string()))?;
    let json =
        serde_json::to_string_pretty(&value).map_err(|e| OpError::invalid(e.to_string()))?;
    Ok((json + "\n", report_markdown(&value)))
}

/// SHA-256 heksadesimal (huruf kecil) dari isi berkas.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(bytes))
}

/// Sidik satu berkas masukan untuk laporan.
pub fn input_digest(role: &'static str, file: impl Into<String>, bytes: &[u8]) -> InputDigest {
    InputDigest {
        role,
        file: file.into(),
        sha256: sha256_hex(bytes),
        bytes: bytes.len() as u64,
    }
}

/// Laporan Markdown dari laporan JSON (komentar PR GitHub Action, CLI,
/// MCP, dan server memakai fungsi yang sama supaya isinya identik).
pub fn report_markdown(r: &Value) -> String {
    let mut out = String::new();
    let verdict = js(r, "verdict");
    let icon = match verdict {
        "pass" => "PASS",
        "fail" => "FAIL",
        _ => "ERROR",
    };
    out.push_str(&format!("## DuCAD Verify: {icon}\n\n"));
    for i in r["inputs"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "- {}: `{}` (sha256 `{}`)\n",
            js(i, "role"),
            js(i, "file"),
            js(i, "sha256").chars().take(12).collect::<String>()
        ));
    }
    out.push_str(&format!(
        "- engine: {} {}\n",
        js(&r["engine"], "name"),
        js(&r["engine"], "version")
    ));
    if let Some(e) = r.get("error").filter(|e| !e.is_null()) {
        out.push_str(&format!(
            "\n**Part could not be loaded:** {}\n",
            js(e, "message")
        ));
    }
    let sm = &r["summary"];
    out.push_str(&format!(
        "\n{} pass · {} fail · {} error · {} warning · {} regression\n\n",
        jn(sm, "pass"),
        jn(sm, "fail"),
        jn(sm, "error"),
        jn(sm, "warn"),
        jn(sm, "regression")
    ));
    if let Some(checks) = r["checks"].as_array().filter(|c| !c.is_empty()) {
        out.push_str(
            "| | Check | Body | Measured | Expected | Reason |\n|---|---|---|---|---|---|\n",
        );
        for c in checks {
            let mark = match (js(c, "status"), js(c, "severity")) {
                ("pass", _) => "pass",
                (_, "warning") => "warn",
                ("fail", _) => "**fail**",
                _ => "**error**",
            };
            let label = c
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_else(|| js(c, "kind"));
            let reason = if js(c, "status") == "pass" {
                String::new()
            } else {
                format!("`{}` {}", js(c, "reason_code"), js(&c["reason"], "en"))
            };
            out.push_str(&format!(
                "| {mark} | {} | {} | {} | {} | {} |\n",
                md_cell(label),
                md_cell(js(c, "body")),
                md_cell(&compact(&c["measured"])),
                md_cell(&compact(&c["expected"])),
                md_cell(&reason)
            ));
        }
    }
    if let Some(reqs) = r["requirements"].as_array().filter(|x| !x.is_empty()) {
        out.push_str("\n### Requirements\n\n| Id | Requirement | Status |\n|---|---|---|\n");
        for q in reqs {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                md_cell(js(q, "id")),
                md_cell(js(q, "text")),
                js(q, "status")
            ));
        }
    }
    if let Some(items) = r["regression"]["items"].as_array() {
        out.push_str("\n### Regression against baseline\n\n| | Body | Metric | Detail |\n|---|---|---|---|\n");
        for i in items {
            let mark = if i["violation"].as_bool() == Some(true) {
                "**fail**"
            } else {
                "ok"
            };
            out.push_str(&format!(
                "| {mark} | {} | {} | {} |\n",
                md_cell(js(i, "body")),
                js(i, "metric"),
                md_cell(js(i, "message"))
            ));
        }
    }
    out.push_str("\n### Not checked\n\n");
    for x in r["not_checked"].as_array().into_iter().flatten() {
        out.push_str(&format!("- {}\n", js(x, "en")));
    }
    out.push_str(&format!("\n_{}_\n", js(&r["scope"], "en")));
    out
}

fn md_cell(t: &str) -> String {
    t.replace('|', "\\|").replace('\n', " ")
}

fn js<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn jn(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn compact(v: &Value) -> String {
    match v {
        Value::Null => "-".into(),
        Value::String(s) => s.clone(),
        other => {
            let t = other.to_string();
            if t.chars().count() > 60 {
                format!("{}…", t.chars().take(59).collect::<String>())
            } else {
                t
            }
        }
    }
}

/// Kunci tingkat atas laporan, urut seperti diserialisasi. Dijaga tes CLI
/// supaya bentuk kontrak tidak berubah diam-diam.
/// JSON Schema laporan (ditulis tangan; tipe laporan hanya `Serialize`).
pub const REPORT_JSON_SCHEMA: &str = include_str!("../schema/verify-report.schema.json");

pub fn report_top_level_keys() -> &'static [&'static str] {
    &[
        "schema",
        "verdict",
        "engine",
        "inputs",
        "process",
        "part",
        "rule_packs",
        "summary",
        "checks",
        "requirements",
        "regression",
        "not_checked",
        "error",
        "scope",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_names_are_safe_and_stable() {
        assert_eq!(
            body_name_from_label("Bracket-Left v2").as_deref(),
            Some("bracket_left_v2")
        );
        assert_eq!(body_name_from_label("  ").as_deref(), None);
        assert_eq!(
            body_name_from_label("3D Part").as_deref(),
            Some("b_3d_part")
        );
        assert_eq!(
            body_name_from_label(&"x".repeat(50)).map(|s| s.len()),
            Some(32)
        );
    }

    #[test]
    fn every_check_kind_has_its_own_reason_code() {
        for kind in crate::tooling::check_kinds() {
            let code = reason_code(&kind, CheckStatus::Fail);
            assert_ne!(code, "CHECK_FAILED", "check '{kind}' has no reason code");
            assert_ne!(
                reason_text(code).en,
                "Check failed.",
                "code {code} has no text"
            );
        }
    }

    #[test]
    fn reason_codes_are_stable() {
        // Kode yang sudah terbit: mengganti salah satunya adalah perubahan
        // kontrak (naikkan REPORT_SCHEMA).
        let published = [
            ("valid", "INVALID_BREP"),
            ("min_wall", "WALL_TOO_THIN"),
            ("hole_count", "HOLE_COUNT_MISMATCH"),
            ("hole_at", "HOLE_MISSING_OR_MISPLACED"),
            ("hole_pattern", "HOLE_PATTERN_MISMATCH"),
            ("planar_face_at", "FACE_MISSING"),
            ("min_draft_angle", "DRAFT_INSUFFICIENT"),
            (IMPORT_COMPLETE, "IMPORT_INCOMPLETE"),
        ];
        for (kind, code) in published {
            assert_eq!(reason_code(kind, CheckStatus::Fail), code);
        }
        assert_eq!(reason_code("min_wall", CheckStatus::Error), "NOT_EVALUATED");
        assert_eq!(reason_code("min_wall", CheckStatus::Pass), "OK");
    }

    #[test]
    fn spec_rejects_wrong_schema_units_and_empty() {
        assert!(VerifySpec::parse(
            r#"{"schema":"x","checks":[{"check":"body_count","expect":1}]}"#
        )
        .is_err());
        assert!(VerifySpec::parse(r#"{"schema":"ducad.verify/1","units":"in","checks":[{"check":"body_count","expect":1}]}"#).is_err());
        assert!(VerifySpec::parse(r#"{"schema":"ducad.verify/1"}"#).is_err());
        assert!(VerifySpec::parse(r#"{"schema":"ducad.verify/1","bogus":1,"checks":[]}"#).is_err());
        assert!(VerifySpec::parse(
            r#"{"schema":"ducad.verify/1","checks":[{"check":"body_count","expect":1}]}"#
        )
        .is_ok());
    }

    #[test]
    fn spec_rejects_unknown_requirement() {
        let t = r#"{"schema":"ducad.verify/1","requirements":[{"id":"R1","text":"t"}],
                   "checks":[{"check":"body_count","expect":1,"requirement":"R9"}]}"#;
        assert!(VerifySpec::parse(t).is_err());
    }
}
