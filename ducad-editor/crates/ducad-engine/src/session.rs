//! `Session` — menjalankan oplog (`Op`) di atas model engine secara atomik
//! (P1.5). Identitas body lewat NAMA (id op pembuatnya), bukan `BodyId`
//! yang berganti saat undo/redo boolean.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ducad_core::{BodyId, UndoStack};
use ducad_io::native::NativeBody;
use ducad_kernel::{ExtrudeExtent, KernelShape, SurfaceKind};
use ducad_sketch::{EntityId, PlaneRef, Sketch, SketchId, SketchSet};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::compute::{self, EdgePick, FacePick, PrimitiveShape, ProfilePick};
use crate::error::{OpError, OpErrorCode, OpResult};
use crate::inspect::{summarize_state, Summary};
use crate::model::{
    AddMultipleSolidsCommand, AddSolidCommand, BodyGeometry, BooleanCommand, BooleanKind,
    DeleteBodyCommand, ModelDoc, ReplaceGeometryCommand, SetBodyMechanicalCommand,
};
use crate::ops::sketch::{build_sketch, resolve_plane_in, ResolvedPlane};
use crate::ops::{
    eval, eval_arr, is_valid_op_id, AxisSpec, BodyMode, BoolKind, ExtrudeDir, HelixSection,
    HoleKindSpec, HoleSpecRef, MaterialSel, MirrorPlane, Num, Op, OutlineSpec, Params, PatternAxis,
    PatternKind,
    PrimitiveSpec, ProfileSel, SplitKeep, SweepPath,
};
use crate::plane::PlaneFrame;

mod direct;
pub mod replay_cache;
mod sheet;

/// Isi field `design` di file `.ducad`: sumber kebenaran part parametrik.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesignDoc {
    /// Versi skema `DesignDoc` (= 1).
    pub schema: u32,
    #[serde(default)]
    pub params: Params,
    #[serde(default)]
    pub oplog: Vec<Op>,
    /// Persyaratan desain yang diperiksa setelah tiap batch (P7).
    #[serde(default)]
    pub checks: Vec<crate::check::CheckItem>,
    /// Body bawaan (file buatan GUI/impor) yang menjadi titik awal replay.
    #[serde(default)]
    pub base_bodies: Vec<NativeBody>,
    /// Sidik jari geometri setelah op terakhir (P1.7).
    #[serde(default)]
    pub fingerprint: String,
    /// Ringkasan geometri per body saat disimpan (format v4). Sidik jari
    /// hash tidak pernah cocok persis bila berkas dibuka backend kernel lain
    /// (volume 6 desimal); ringkasan ini dibandingkan dengan toleransi.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub geometry: Vec<BodySummary>,
    /// Konfigurasi varian (P19). Kosong = hanya "Default".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<ducad_core::Configuration>,
    /// Nama konfigurasi aktif; `None` = "Default" (tanpa penimpaan).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_configuration: Option<String>,
    /// Lembar gambar tersimpan (P21.6). Bukan op: anotasi/tata letak tidak
    /// mengubah geometri (lihat `docs/adr/0007-drawing-spec.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawings: Vec<ducad_io::drawing::DrawingSpec>,
    /// Brief desain + persyaratan bernomor (W0). Bukan op.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<crate::brief::DesignBrief>,
    /// Status rilis paket + riwayat revisi (W5). Bukan op.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<crate::brief::ReleaseInfo>,
    /// Susunan lembar paket desain (W2); `None` = otomatis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<crate::package::PackageSpec>,
    /// Op yang dinonaktifkan pengguna dari Feature Tree (Step 2
    /// `PLAN_DESIGNER_UX`), berlaku untuk semua konfigurasi.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suppressed: Vec<String>,
}

impl DesignDoc {
    /// Lembar gambar tersimpan bernama `name`.
    pub fn drawing(&self, name: &str) -> Option<&ducad_io::drawing::DrawingSpec> {
        self.drawings.iter().find(|d| d.name == name)
    }

    /// Simpan/ganti lembar gambar menurut namanya.
    pub fn upsert_drawing(&mut self, spec: ducad_io::drawing::DrawingSpec) {
        match self.drawings.iter_mut().find(|d| d.name == spec.name) {
            Some(slot) => *slot = spec,
            None => self.drawings.push(spec),
        }
    }

    /// Konfigurasi aktif, bila ada dan dikenal.
    pub fn active(&self) -> Option<&ducad_core::Configuration> {
        let name = self.active_configuration.as_deref()?;
        self.configurations.iter().find(|c| c.name == name)
    }

    /// Parameter dasar ditimpa parameter konfigurasi aktif — inilah yang
    /// dipakai setiap evaluasi `$nama`.
    pub fn effective_params(&self) -> Params {
        let mut params = self.params.clone();
        if let Some(cfg) = self.active() {
            params.extend(cfg.params.iter().map(|(k, v)| (k.clone(), *v)));
            // Paritas 4.11: aturan "jika … maka …" konfigurasi aktif.
            ducad_core::apply_rules(&cfg.rules, &mut params);
        }
        params
    }

    /// Op `id` dinonaktifkan (Feature Tree atau konfigurasi aktif).
    pub fn is_suppressed(&self, id: &str) -> bool {
        self.suppressed.iter().any(|s| s == id)
            || self
                .active()
                .is_some_and(|c| c.suppressed_ops.iter().any(|s| s == id))
    }
}

impl Default for DesignDoc {
    fn default() -> Self {
        Self {
            schema: 1,
            params: Params::new(),
            oplog: Vec::new(),
            checks: Vec::new(),
            base_bodies: Vec::new(),
            fingerprint: String::new(),
            geometry: Vec::new(),
            configurations: Vec::new(),
            active_configuration: None,
            drawings: Vec::new(),
            brief: None,
            release: None,
            package: None,
            suppressed: Vec::new(),
        }
    }
}

/// Hasil satu op.
#[derive(Debug, Clone, Serialize)]
pub struct OpOutcome {
    pub op_index: usize,
    pub op_id: String,
    pub kind: &'static str,
    pub created: Vec<String>,
    pub modified: Vec<String>,
    pub removed: Vec<String>,
    pub warnings: Vec<String>,
    pub detail: serde_json::Value,
}

/// Hasil satu batch `run`.
#[derive(Debug, Clone, Serialize)]
pub struct BatchReport {
    pub committed: bool,
    pub outcomes: Vec<OpOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<OpError>,
    /// Keadaan SETELAH batch (atau setelah rollback).
    pub summary: Summary,
    /// Hasil `design.checks` setelah batch ter-commit (bila ada check).
    /// Check yang gagal TIDAK membatalkan batch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<crate::check::CheckResult>>,
}

/// Metadata sesi di luar model/sketch — bagian yang diklon saat batch dan
/// dikembalikan saat rollback.
#[derive(Debug, Clone, Default)]
pub struct SessionMeta {
    pub design: DesignDoc,
    /// Id sketch → bidangnya.
    pub frames: BTreeMap<String, PlaneFrame>,
    /// Id sketch → slot di `SketchSet`.
    pub sketch_ids: BTreeMap<String, SketchId>,
    /// Id op `sketch` → slot GUI yang menjadi sumbernya (ADR 0010). Op
    /// `sketch` dengan id terikat memakai slot itu apa adanya: tidak membuat
    /// slot baru dan tidak menimpa isinya. Kosong di sesi headless/replay
    /// berkas, sehingga slot dibangun dari spec seperti biasa.
    pub live_sketches: BTreeMap<String, SketchId>,
    /// Nama body → id op yang meleburnya/menghapusnya.
    pub consumed: BTreeMap<String, String>,
    /// Penghitung datum (`PlaneRef::Datum(n)`), mulai 1.
    pub datum_counter: u32,
    /// Peringatan tingkat sesi (mis. `"oplog_stale"`).
    pub warnings: Vec<String>,
    /// Id sketch → entitas yang namanya dibuat otomatis oleh `build_sketch`.
    /// Dipakai penamaan body per-objek: menebak dari pola `e<n>` salah untuk
    /// nama eksplisit seperti `"e5"`.
    pub auto_named: BTreeMap<String, std::collections::BTreeSet<EntityId>>,
    /// Id studi → hasil simulasi terakhir + tanda tangannya (P17). Tidak
    /// disimpan ke berkas.
    pub sim_results: BTreeMap<String, crate::sim::StudyResult>,
    /// Hasil studi frekuensi/buckling/termal (P18), dengan tanda tangan yang
    /// sama artinya dengan `sim_results`.
    pub analysis_results: BTreeMap<String, crate::sim::AnalysisResult>,
    /// Nama body → model sheet metal-nya (P19); dibangun ulang saat replay.
    pub sheet_metal: BTreeMap<String, SheetMetalState>,
    /// Nama body → sebutan part standar untuk BOM (P20).
    pub standard_parts: BTreeMap<String, String>,
    /// Nama body → ulir yang tercatat (kosmetik maupun fisik) (P20).
    pub threads: BTreeMap<String, Vec<ThreadNote>>,
    /// Nama lembar → sidik jari geometri saat terakhir dirender (P21):
    /// berbeda dari sidik jari kini = lembar kedaluwarsa. Tidak disimpan.
    pub drawing_rendered: BTreeMap<String, String>,
    /// Id op `construct_axis` → sumbu datum (`"axis:<id>"`); dibangun ulang
    /// saat replay.
    pub datum_axes: BTreeMap<String, crate::datum::Axis>,
    /// Id op `construct_point` → titik datum (`"point:<id>"`).
    pub datum_points: BTreeMap<String, [f64; 3]>,
    /// Salinan sketch SEBELUM diubah op batch berjalan (`sketch_project`
    /// menambah entitas ke sketch yang sudah ada). Rollback memulihkannya;
    /// commit mengosongkannya. Bukan bagian berkas.
    pub sketch_backups: Vec<(SketchId, Sketch)>,
}

/// Catatan satu ulir pada body.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThreadNote {
    pub id: String,
    /// Mis. `"M10x1.5"`.
    pub designation: String,
    pub length: f64,
    pub left_handed: bool,
    pub cosmetic: bool,
}

/// Keadaan sheet metal satu body.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetMetalState {
    pub model: ducad_core::SheetMetalModel,
    /// Bidang sketsa pelat dasar.
    pub frame: PlaneFrame,
    /// Body sedang berbentuk pola datar (`unfold`).
    pub unfolded: bool,
}

/// Pinjaman state sesi — logika `run`/`body`/`sketch` ditulis di sini agar
/// `DuCADApp` kelak bisa menjalankan op di atas state miliknya sendiri (P5).
pub struct SessionCore<'a> {
    pub model: &'a mut ModelDoc,
    pub model_undo: &'a mut UndoStack<ModelDoc>,
    pub sketches: &'a mut SketchSet,
    pub meta: &'a mut SessionMeta,
}

pub struct Session {
    model: ModelDoc,
    model_undo: UndoStack<ModelDoc>,
    sketches: SketchSet,
    meta: SessionMeta,
    /// Riwayat undo tingkat sesi (batch op dan edit di tempat).
    history: Vec<UndoStep>,
    redo: Vec<RedoStep>,
    /// Proposal tertunda (maks [`MAX_PROPOSALS`], yang tertua dibuang).
    proposals: std::collections::VecDeque<StoredProposal>,
    next_proposal: u32,
}

/// Jumlah proposal tertunda yang disimpan per sesi.
pub const MAX_PROPOSALS: usize = 8;

struct StoredProposal {
    id: String,
    ops: Vec<Op>,
    /// Bagian non-append (P11): params baru, op yang diganti, dan id op
    /// yang dihapus.
    edit: Option<(Option<Params>, Vec<ReplaceOp>, Vec<String>)>,
    base_fingerprint: String,
}

/// Penggantian satu op di oplog (id op tetap).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplaceOp {
    pub id: String,
    pub op: Op,
}

/// Proposal perubahan (ghost preview, P8.4): batch yang sudah dijalankan
/// lalu dibatalkan, beserta diff body-nya.
#[derive(Debug, Clone, Serialize)]
pub struct Proposal {
    pub id: String,
    pub ops: Vec<Op>,
    /// Params baru (proposal dari `propose_edit`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Params>,
    /// Op yang diganti (proposal dari `propose_edit`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replace: Vec<ReplaceOp>,
    /// Id op yang dihapus dari oplog.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<String>,
    /// `committed = false`.
    pub report: BatchReport,
    pub diff: Vec<crate::diff::BodyDiff>,
    pub base_fingerprint: String,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------
// Pencarian nama.
// ---------------------------------------------------------------------

/// Geometri satu body dasar (`design.base_bodies`).
fn base_body_shape(nb: &NativeBody) -> OpResult<KernelShape> {
    let mut warnings = Vec::new();
    nb.resolve_shape(&mut warnings)
        .map_err(|e| {
            OpError::new(
                OpErrorCode::Io,
                format!("gagal membaca body dasar '{}': {e:#}", nb.name),
            )
        })?
        .ok_or_else(|| {
            OpError::new(
                OpErrorCode::Io,
                format!(
                    "body dasar '{}' tidak membawa STEP maupun cache yang cocok ({})",
                    nb.name,
                    warnings.join("; ")
                ),
            )
        })
}

fn find_body(model: &ModelDoc, name: &str) -> Option<BodyId> {
    model
        .doc
        .bodies
        .iter()
        .find(|(_, b)| b.name == name)
        .map(|(id, _)| id)
}

fn body_lookup<'m>(
    model: &'m ModelDoc,
    meta: &SessionMeta,
    name: &str,
) -> OpResult<(BodyId, &'m BodyGeometry)> {
    if let Some(id) = find_body(model, name) {
        if let Some(geo) = model.geometry.get(id) {
            return Ok((id, geo));
        }
    }
    if let Some(by) = meta.consumed.get(name) {
        return Err(OpError::new(
            OpErrorCode::BodyConsumed,
            format!("body '{name}' sudah dilebur/dihapus oleh op '{by}'"),
        )
        .with_hint(format!("rujuk body hasil op '{by}'"))
        .with_context(serde_json::json!({ "body": name, "consumed_by": by })));
    }
    let mut known: Vec<&str> = model.doc.bodies.values().map(|b| b.name.as_str()).collect();
    known.sort();
    Err(OpError::new(
        OpErrorCode::UnknownRef,
        format!("body '{name}' tidak dikenal (body yang ada: {known:?})"),
    )
    .with_context(serde_json::json!({ "body": name, "available": known })))
}

fn clone_shape(shape: &KernelShape) -> OpResult<KernelShape> {
    ducad_kernel::clone_shape(shape).map_err(|e| OpError::kernel("Salin shape", e))
}

// ---------------------------------------------------------------------
// Edit oplog di tempat (P11, P16).
// ---------------------------------------------------------------------

/// Design hasil edit: params diganti, op diganti di tempat (id tetap), op
/// di `remove` dibuang, lalu `append` ditambahkan di akhir. Fungsi murni —
/// dipakai [`Session`] dan jembatan live GUI.
pub fn edit_design(
    base: &DesignDoc,
    params: Option<&Params>,
    replace: &[ReplaceOp],
    remove: &[String],
    append: &[Op],
) -> OpResult<DesignDoc> {
    let mut design = base.clone();
    let unknown = |id: &str, design: &DesignDoc| {
        let known: Vec<&str> = design.oplog.iter().map(|o| o.id()).collect();
        OpError::new(
            OpErrorCode::UnknownRef,
            format!("op '{id}' is not in the oplog"),
        )
        .with_hint("list the existing op ids with get_oplog")
        .with_context(serde_json::json!({ "ops": known }))
    };
    if let Some(p) = params {
        design.params = p.clone();
    }
    for r in replace {
        if remove.contains(&r.id) {
            return Err(OpError::invalid(format!(
                "op '{}' cannot be both replaced and removed",
                r.id
            )));
        }
        let Some(pos) = design.oplog.iter().position(|o| o.id() == r.id) else {
            return Err(unknown(&r.id, &design));
        };
        if r.op.id() != r.id {
            return Err(OpError::invalid(format!(
                "replacement op has id '{}' but must use id '{}'",
                r.op.id(),
                r.id
            )));
        }
        design.oplog[pos] = r.op.clone();
    }
    for id in remove {
        let before = design.oplog.len();
        design.oplog.retain(|o| o.id() != id);
        if design.oplog.len() == before {
            return Err(unknown(id, base));
        }
    }
    design.oplog.extend(append.iter().cloned());
    Ok(design)
}

/// Hasil [`preview_edit`]: sesi hasil replay + laporan + diff body.
pub struct EditPreview {
    /// Sesi baru hasil replay design yang diedit (siap diadopsi).
    pub session: Session,
    /// `committed = false`; `summary` = keadaan usulan.
    pub report: BatchReport,
    pub diff: Vec<crate::diff::BodyDiff>,
    pub shapes: crate::diff::DiffShapes,
}

/// Paritas 4.11: pratinjau konfigurasi `name` tanpa mengaktifkannya —
/// replay di sesi baru lalu diff terhadap `current`.
pub fn preview_configuration(current: &ModelDoc, base: &DesignDoc, name: &str) -> OpResult<EditPreview> {
    let mut design = base.clone();
    design.active_configuration = if name == ducad_core::DEFAULT_CONFIGURATION {
        None
    } else if design.configurations.iter().any(|c| c.name == name) {
        Some(name.to_string())
    } else {
        return Err(OpError::new(
            OpErrorCode::UnknownRef,
            format!("konfigurasi '{name}' tidak dikenal"),
        ));
    };
    preview_edit(current, &design, None, &[], &[], &[])
}

/// Uji edit oplog (lihat [`edit_design`]) tanpa menyentuh model pemanggil:
/// replay pada sesi baru lalu diff terhadap `current`. Dipakai jembatan
/// live GUI, yang memegang model dan undo-nya sendiri.
pub fn preview_edit(
    current: &ModelDoc,
    base: &DesignDoc,
    params: Option<&Params>,
    replace: &[ReplaceOp],
    remove: &[String],
    append: &[Op],
) -> OpResult<EditPreview> {
    let design = edit_design(base, params, replace, remove, append)?;
    let before = crate::diff::snapshot_bodies(current);
    let (session, mut report) = Session::rebuild(DesignDoc {
        fingerprint: String::new(),
        ..design
    })
    .map_err(|e| with_remove_hint(e, remove))?;
    let after = crate::diff::snapshot_bodies(&session.model);
    let (diff, shapes, _) = crate::diff::diff_bodies(before, after, true);
    report.committed = false;
    report.summary = session.summary();
    Ok(EditPreview {
        session,
        report,
        diff,
        shapes,
    })
}

/// Bagian design yang dipulihkan undo/redo: params dasar + oplog. Checks,
/// brief, drawing, dan konfigurasi tidak ikut (sama seperti sebelumnya).
#[derive(Debug, Clone)]
struct ModelState {
    params: Params,
    oplog: Vec<Op>,
}

/// Satu langkah undo tingkat sesi (Step 1a `PLAN_DESIGNER_UX`).
#[derive(Debug, Clone)]
enum UndoStep {
    /// Batch op yang ditambahkan di ujung oplog: undo = potong oplog ke
    /// panjang ini. Murah disimpan; valid karena semua langkah di atasnya
    /// sudah di-undo lebih dulu, sehingga oplog saat itu sama persis.
    Truncate(usize),
    /// Edit di tempat (`set_params`, `replace_op`, `remove_op`, proposal
    /// edit): keadaan SEBELUM edit.
    Restore(ModelState),
}

/// Satu langkah redo.
#[derive(Debug, Clone)]
enum RedoStep {
    /// Batch yang di-undo; redo = jalankan lagi.
    Ops(Vec<Op>),
    /// Keadaan SESUDAH edit yang di-undo.
    Restore(ModelState),
}

/// Batas langkah undo per sesi; yang tertua dibuang.
pub const MAX_UNDO_STEPS: usize = 256;

/// Replay gagal setelah menghapus op: rujukan yang putus hampir selalu
/// berarti op lain masih memakai op yang dihapus.
fn with_remove_hint(e: OpError, remove: &[String]) -> OpError {
    if remove.is_empty() || e.code != OpErrorCode::UnknownRef {
        return e;
    }
    let by = e.op_id.clone().unwrap_or_else(|| "a later op".into());
    e.with_hint(format!(
        "op '{by}' still references the removed op(s) ({}); remove it as well or change its reference with replace_op",
        remove.join(", ")
    ))
}

// ---------------------------------------------------------------------
// Sidik jari (P1.7).
// ---------------------------------------------------------------------

/// Ringkasan geometri satu body (lihat [`DesignDoc::geometry`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodySummary {
    pub name: String,
    /// mm³.
    pub volume: f64,
    /// Bbox mesh `[min, max]`, mm.
    pub bbox: [[f64; 3]; 2],
}

/// Ringkasan geometri semua body, terurut nama.
pub fn body_summary(model: &ModelDoc) -> Vec<BodySummary> {
    let mut out: Vec<BodySummary> = model
        .doc
        .bodies
        .iter()
        .filter_map(|(id, b)| {
            let geo = model.geometry.get(id)?;
            let (lo, hi) = geo.mesh.bounding_box().unwrap_or(([0.0; 3], [0.0; 3]));
            Some(BodySummary {
                name: b.name.clone(),
                volume: geo.shape.volume().abs(),
                bbox: [lo.map(f64::from), hi.map(f64::from)],
            })
        })
        .collect();
    out.sort_by(|x, y| x.name.cmp(&y.name));
    out
}

/// Dua ringkasan sama dalam toleransi lintas-backend: nama sama, volume
/// relatif ±1e-3, bbox ±(0,05 mm + 1e-3·diagonal) — bbox mesh tampilan
/// berbeda sampai satu toleransi chord antar-backend.
pub fn same_geometry(a: &[BodySummary], b: &[BodySummary]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    a.iter().all(|x| {
        let Some(y) = b.iter().find(|y| y.name == x.name) else {
            return false;
        };
        let diag = (0..3)
            .map(|k| (x.bbox[1][k] - x.bbox[0][k]).powi(2))
            .sum::<f64>()
            .sqrt();
        let tol = 0.05 + 1e-3 * diag;
        (x.volume - y.volume).abs() <= 1e-3 * x.volume.max(y.volume).max(1e-9)
            && (0..2).all(|i| (0..3).all(|k| (x.bbox[i][k] - y.bbox[i][k]).abs() <= tol))
    })
}

/// FNV-1a 64-bit heksadesimal atas string kanonik: untuk tiap body terurut
/// nama `name|volume(6 desimal)|bbox min/max (4 desimal)|jumlah face`.
pub fn fingerprint(model: &ModelDoc) -> String {
    let mut rows: Vec<String> = model
        .doc
        .bodies
        .iter()
        .filter_map(|(id, b)| {
            let geo = model.geometry.get(id)?;
            let (min, max) = geo.mesh.bounding_box().unwrap_or(([0.0; 3], [0.0; 3]));
            let f4 = |v: f32| format!("{:.4}", v as f64);
            let faces = ducad_kernel::enumerate_faces(&geo.shape).len();
            Some(format!(
                "{}|{:.6}|{},{},{}|{},{},{}|{}",
                b.name,
                geo.shape.volume().abs(),
                f4(min[0]),
                f4(min[1]),
                f4(min[2]),
                f4(max[0]),
                f4(max[1]),
                f4(max[2]),
                faces
            ))
        })
        .collect();
    rows.sort();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in rows.join("\n").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

// ---------------------------------------------------------------------
// SessionCore: eksekusi op.
// ---------------------------------------------------------------------

impl SessionCore<'_> {
    pub fn body(&self, name: &str) -> OpResult<(BodyId, &BodyGeometry)> {
        body_lookup(self.model, self.meta, name)
    }

    pub fn sketch(&self, id: &str) -> OpResult<(&Sketch, &PlaneFrame)> {
        let (Some(sid), Some(frame)) = (self.meta.sketch_ids.get(id), self.meta.frames.get(id))
        else {
            let known: Vec<&str> = self.meta.sketch_ids.keys().map(String::as_str).collect();
            return Err(OpError::new(
                OpErrorCode::UnknownRef,
                format!("sketch '{id}' tidak dikenal (sketch yang ada: {known:?})"),
            )
            .with_context(serde_json::json!({ "sketch": id, "available": known })));
        };
        let sketch = self.sketches.sketch(*sid).ok_or_else(|| {
            OpError::new(
                OpErrorCode::UnknownRef,
                format!("slot sketch '{id}' hilang"),
            )
        })?;
        Ok((sketch, frame))
    }

    fn summary(&self) -> Summary {
        summarize_state(self.model, self.sketches, self.meta, None, false, 0)
    }

    /// Jalankan `ops` tanpa mengubah model (batch lalu rollback) dan
    /// kembalikan diff body + geometri selisihnya. Inti `Session::propose`
    /// (P8.4), dipakai juga jembatan live di GUI yang tidak memiliki
    /// `Session` sendiri.
    pub fn propose(
        &mut self,
        ops: Vec<Op>,
    ) -> OpResult<(
        BatchReport,
        Vec<crate::diff::BodyDiff>,
        crate::diff::DiffShapes,
        String,
    )> {
        let before = crate::diff::snapshot_bodies(self.model);
        let base_fingerprint = fingerprint(self.model);
        let (report, after) = self.run_with(ops, true, crate::diff::snapshot_bodies);
        if let Some(e) = report.error.clone() {
            return Err(e);
        }
        let (diff, shapes, _) = crate::diff::diff_bodies(before, after.unwrap_or_default(), true);
        Ok((report, diff, shapes, base_fingerprint))
    }

    /// Jalankan `ops` secara atomik (algoritma P1.5).
    pub fn run(&mut self, ops: Vec<Op>, dry_run: bool) -> BatchReport {
        self.run_with(ops, dry_run, |_| ()).0
    }

    /// Seperti [`SessionCore::run`], plus `inspect` yang dipanggil atas model
    /// SETELAH semua op berhasil dan SEBELUM commit/rollback (dipakai
    /// `propose` untuk mengambil geometri hasil lalu membatalkannya).
    pub fn run_with<T>(
        &mut self,
        ops: Vec<Op>,
        dry_run: bool,
        inspect: impl FnOnce(&ModelDoc) -> T,
    ) -> (BatchReport, Option<T>) {
        self.run_observed(ops, dry_run, inspect, None)
    }

    /// [`SessionCore::run_with`] plus `on_op(i, core, outcomes)` setelah tiap
    /// op ke-`i` berhasil (sebelum commit; `outcomes` = outcome op `0..=i`).
    /// Dipakai cache checkpoint replay.
    #[allow(clippy::type_complexity)]
    fn run_observed<T>(
        &mut self,
        ops: Vec<Op>,
        dry_run: bool,
        inspect: impl FnOnce(&ModelDoc) -> T,
        mut on_op: Option<&mut dyn FnMut(usize, &SessionCore<'_>, &[OpOutcome])>,
    ) -> (BatchReport, Option<T>) {
        let saved = self.meta.clone();
        self.model_undo.begin("batch");
        let mut new_sketches: Vec<SketchId> = Vec::new();
        let mut outcomes = Vec::with_capacity(ops.len());
        let mut used: HashSet<String> = self
            .meta
            .design
            .oplog
            .iter()
            .map(|o| o.id().to_string())
            .chain(self.meta.sketch_ids.keys().cloned())
            .chain(self.model.doc.bodies.values().map(|b| b.name.clone()))
            .collect();

        let mut failure: Option<OpError> = None;
        for (i, op) in ops.iter().enumerate() {
            // Op yang di-suppress konfigurasi aktif tetap tercatat di oplog
            // (id-nya terpakai) tetapi tidak diterapkan.
            let result = self.check_id(op, &used).and_then(|_| {
                if self.meta.design.is_suppressed(op.id()) {
                    return Ok(OpOutcome {
                        op_index: i,
                        op_id: op.id().to_string(),
                        kind: op.kind(),
                        created: Vec::new(),
                        modified: Vec::new(),
                        removed: Vec::new(),
                        warnings: vec!["suppressed".to_string()],
                        detail: serde_json::Value::Null,
                    });
                }
                crate::compute::check_op_magnitudes(op)?;
                // Peringatan kernel (mis. boolean truck yang diulang dengan
                // pemotong digeser) ikut ke `warnings` op (PLAN_MIGRASI_TRUCK 5.3).
                let (result, kernel_warnings) = ducad_kernel::capture_kernel_warnings(|| {
                    crate::guard::catch_op_panic(&format!("op {}", op.id()), || {
                        self.apply(op, i, &mut new_sketches)
                    })
                });
                result.map(|mut outcome| {
                    outcome.warnings.extend(kernel_warnings);
                    outcome
                })
            });
            match result {
                Ok(outcome) => {
                    used.insert(op.id().to_string());
                    outcomes.push(outcome);
                    if let Some(f) = on_op.as_mut() {
                        f(i, self, &outcomes);
                    }
                }
                Err(mut e) => {
                    e.op_index = Some(i);
                    e.op_id = Some(op.id().to_string());
                    // Diagnosis + fix terverifikasi, SEBELUM rollback: model
                    // masih berisi hasil op 0..i-1 dari batch ini (P9.2).
                    // Diagnosis pun dipagari: ia menjalankan op percobaan di kernel.
                    let e = crate::guard::catch_op_panic(&format!("diagnosis op {}", op.id()), || {
                        Ok(crate::diagnose::diagnose(self, op, e.clone(), &ops))
                    })
                    .unwrap_or(e);
                    failure = Some(e);
                    break;
                }
            }
        }

        let inspected = failure.is_none().then(|| inspect(self.model));
        if failure.is_some() || dry_run {
            self.model_undo.rollback(self.model);
            self.restore_sketch_backups(0);
            for sid in new_sketches {
                self.sketches.remove(sid);
            }
            *self.meta = saved;
            let report = BatchReport {
                committed: false,
                outcomes,
                error: failure,
                summary: self.summary(),
                checks: None,
            };
            return (report, inspected);
        }

        self.model_undo.commit();
        self.meta.sketch_backups.clear();
        self.meta.design.oplog.extend(ops);
        self.meta.design.fingerprint = fingerprint(self.model);
        let checks = (!self.meta.design.checks.is_empty())
            .then(|| crate::check::run_checks_on(self.model, self.meta, &self.meta.design.checks));
        let report = BatchReport {
            committed: true,
            outcomes,
            error: None,
            summary: self.summary(),
            checks,
        };
        (report, inspected)
    }

    /// Model sheet metal body `name`, atau error yang menjelaskan caranya.
    fn sheet_state(&self, name: &str) -> OpResult<&SheetMetalState> {
        self.meta.sheet_metal.get(name).ok_or_else(|| {
            let known: Vec<&str> = self.meta.sheet_metal.keys().map(String::as_str).collect();
            OpError::invalid(format!(
                "body '{name}' bukan part sheet metal (yang ada: {known:?})"
            ))
            .with_hint("sheet metal ops only work on a body created by op base_flange")
            .with_context(serde_json::json!({ "body": name, "sheet_metal_bodies": known }))
        })
    }

    /// Tambah flange (rantai `segments`) pada setiap sisi pelat dasar yang
    /// ditunjuk selector `edges`, lalu ganti geometri body. Beberapa sisi →
    /// id flange `id`, `id_2`, ….
    fn add_flanges(
        &mut self,
        id: &str,
        body: &str,
        edges: &str,
        relief: ducad_core::ReliefKind,
        label: &'static str,
        segments: impl Fn(&ducad_core::SheetMetalModel) -> OpResult<Vec<ducad_core::BendSegment>>,
    ) -> OpResult<()> {
        let (bid, geo) = self.body(body)?;
        let state = self.sheet_state(body)?.clone();
        if state.unfolded {
            return Err(OpError::invalid(format!(
                "body '{body}' sedang terbentang; jalankan op fold dulu"
            )));
        }
        let picked = crate::select::select_edges(&geo.shape, edges)?;
        let all = ducad_kernel::enumerate_edges(&geo.shape);
        let infos: Vec<ducad_kernel::EdgeInfo> = picked
            .iter()
            .filter_map(|i| all.iter().find(|e| e.index == *i).cloned())
            .collect();
        let targets = compute::sheet_metal::match_edges(&state.model, &state.frame, &infos)?;
        let mut model = state.model.clone();
        let chain = segments(&model)?;
        let mut n = 0;
        for target in targets {
            match target {
                compute::sheet_metal::EdgeTarget::Base(edge) => {
                    model.flanges.push(ducad_core::Flange {
                        id: if n == 0 {
                            id.to_string()
                        } else {
                            format!("{id}_{}", n + 1)
                        },
                        edge,
                        segments: chain.clone(),
                        relief,
                    });
                    n += 1;
                }
                // Flange di ujung flange lain: rantai segmennya diperpanjang.
                compute::sheet_metal::EdgeTarget::Tip(k) => {
                    if let Some(f) = model.flanges.get_mut(k) {
                        f.segments.extend(chain.iter().copied());
                    }
                }
            }
        }
        model.validate().map_err(OpError::invalid)?;
        let new_geo = compute::sheet_metal::folded(&model, &state.frame)?;
        self.exec(Box::new(ReplaceGeometryCommand::new(label, bid, new_geo)));
        if let Some(s) = self.meta.sheet_metal.get_mut(body) {
            s.model = model;
        }
        Ok(())
    }

    fn check_id(&self, op: &Op, used: &HashSet<String>) -> OpResult<()> {
        let id = op.id();
        if !is_valid_op_id(id) {
            return Err(OpError::invalid(format!(
                "id op '{id}' tidak valid: harus cocok ^[a-z][a-z0-9_]{{0,31}}$"
            )));
        }
        if used.contains(id) {
            return Err(OpError::new(
                OpErrorCode::DuplicateId,
                format!("id '{id}' sudah dipakai op, sketch, atau body lain"),
            ));
        }
        Ok(())
    }

    /// Coba `op` di atas keadaan saat ini lalu batalkan seluruh efeknya
    /// (dipakai verifikasi fix P9). Undo stack asli ditukar sementara dengan
    /// stack kosong sehingga transaksi batch yang sedang terbuka tidak
    /// tersentuh.
    pub(crate) fn try_op(&mut self, op: &Op) -> bool {
        let saved_meta = self.meta.clone();
        let backup_mark = self.meta.sketch_backups.len();
        let mut temp = UndoStack::default();
        std::mem::swap(self.model_undo, &mut temp);
        self.model_undo.begin("verifikasi");
        let mut new_sketches = Vec::new();
        let ok = self.apply(op, 0, &mut new_sketches).is_ok();
        self.model_undo.rollback(self.model);
        std::mem::swap(self.model_undo, &mut temp);
        self.restore_sketch_backups(backup_mark);
        for sid in new_sketches {
            self.sketches.remove(sid);
        }
        *self.meta = saved_meta;
        ok
    }

    /// Kembalikan isi sketch yang diubah sejak cadangan ke-`from` (urutan
    /// terbalik, sehingga cadangan tertua — keadaan asli — dipulihkan terakhir).
    fn restore_sketch_backups(&mut self, from: usize) {
        let from = from.min(self.meta.sketch_backups.len());
        let taken: Vec<(SketchId, Sketch)> = self.meta.sketch_backups.drain(from..).collect();
        for (sid, sketch) in taken.into_iter().rev() {
            if let Some(slot) = self.sketches.sketch_mut(sid) {
                *slot = sketch;
            }
        }
    }

    fn exec(&mut self, cmd: Box<dyn ducad_core::Command<ModelDoc>>) {
        self.model_undo.execute(cmd, self.model);
    }

    /// Hasil op ubah-body: ganti geometri `body` di tempat, atau — bila
    /// `copy` — tambahkan sebagai body baru bernama `id` (body asal utuh).
    #[allow(clippy::too_many_arguments)]
    fn place_modified(
        &mut self,
        id: &str,
        body: &str,
        bid: BodyId,
        label: &'static str,
        geo: BodyGeometry,
        copy: bool,
        out: &mut OpOutcome,
    ) {
        if copy {
            // Salinan mewarisi material visual + mekanik body asal; tanpa ini
            // salinan jatuh ke material default dan replay oplog
            // menghilangkan pilihan material pengguna.
            let (material, mechanical) = self
                .model
                .doc
                .bodies
                .get(bid)
                .map(|b| (b.material, b.mechanical.clone()))
                .unwrap_or_default();
            self.exec(Box::new(
                AddSolidCommand::new(label, geo)
                    .with_body_name(id.to_string())
                    .with_material(material),
            ));
            if mechanical.is_some() {
                if let Ok((new_id, _)) = self.body(id) {
                    self.exec(Box::new(SetBodyMechanicalCommand::new(
                        label, new_id, mechanical,
                    )));
                }
            }
            out.created.push(id.to_string());
        } else {
            self.exec(Box::new(ReplaceGeometryCommand::new(label, bid, geo)));
            out.modified.push(body.to_string());
        }
    }

    fn body_shape_clone(&self, name: &str) -> OpResult<KernelShape> {
        clone_shape(&self.body(name)?.1.shape)
    }

    /// Extrude `up_to`: jarak bertanda dari bidang sketsa `sketch` ke face
    /// planar `face` yang sejajar bidang itu.
    fn up_to_extent(
        &self,
        sketch: &str,
        face: &crate::ops::FaceRef,
        direction: ExtrudeDir,
        params: &Params,
    ) -> OpResult<ExtrudeExtent> {
        if direction != ExtrudeDir::Normal {
            return Err(OpError::invalid("extrude 'up_to' tidak bisa digabung dengan 'direction'")
                .with_hint("hapus 'direction': sisi extrude diambil dari letak face"));
        }
        let frame = *self.sketch(sketch)?.1;
        let lookup = |name: &str| self.body_shape_clone(name);
        let (f, _) = crate::compute::datum::one_face(&face.body, &face.face, &self.datum_ctx(params, &lookup))?;
        if f.kind != SurfaceKind::Plane {
            return Err(OpError::invalid(format!(
                "face 'up_to' \"{}\" pada body '{}' bukan bidang datar (jenis {:?})",
                face.face, face.body, f.kind
            )));
        }
        let n = frame.normal_v();
        if DVec3::from(f.normal).cross(n).length() > 1e-6 {
            return Err(OpError::invalid(format!(
                "face 'up_to' \"{}\" tidak sejajar bidang sketsa '{sketch}'",
                face.face
            ))
            .with_hint("pilih face yang sejajar bidang sketsa, atau pakai 'distance'"));
        }
        let d = (DVec3::from(f.centroid) - frame.origin_v()).dot(n);
        if d.abs() < 1e-9 {
            return Err(OpError::invalid(format!(
                "face 'up_to' \"{}\" terletak di bidang sketsa (jarak 0)",
                face.face
            )));
        }
        Ok(ExtrudeExtent::Blind(d))
    }

    /// Konteks resolusi datum (Fase 1): param, pencari body, sumbu & titik
    /// datum yang sudah dibuat.
    fn datum_ctx<'c>(
        &'c self,
        params: &'c Params,
        lookup: &'c dyn Fn(&str) -> OpResult<KernelShape>,
    ) -> crate::compute::datum::DatumCtx<'c> {
        crate::compute::datum::DatumCtx {
            params,
            body_shape: lookup,
            axes: &self.meta.datum_axes,
            points: &self.meta.datum_points,
        }
    }

    fn apply(
        &mut self,
        op: &Op,
        index: usize,
        new_sketches: &mut Vec<SketchId>,
    ) -> OpResult<OpOutcome> {
        let mut out = OpOutcome {
            op_index: index,
            op_id: op.id().to_string(),
            kind: op.kind(),
            created: Vec::new(),
            modified: Vec::new(),
            removed: Vec::new(),
            warnings: Vec::new(),
            detail: serde_json::Value::Null,
        };
        let params = self.meta.design.effective_params();
        match op {
            Op::Sketch {
                id,
                plane,
                entities,
                constraints,
            } => {
                let resolved = {
                    let lookup = |name: &str| self.body_shape_clone(name);
                    resolve_plane_in(plane, &self.datum_ctx(&params, &lookup))?
                };
                let built = build_sketch(entities, constraints, &params)?;
                let (frame, plane_ref) = match resolved {
                    ResolvedPlane::Standard(f, r) => (f, r),
                    ResolvedPlane::Datum(f) => {
                        self.meta.datum_counter += 1;
                        (f, PlaneRef::Datum(self.meta.datum_counter))
                    }
                };
                let entity_count = built.names.len();
                let live = self
                    .meta
                    .live_sketches
                    .get(id)
                    .copied()
                    .filter(|sid| self.sketches.get(*sid).is_some());
                let sid = match live {
                    // Slot GUI terikat: GUI adalah sumber isinya.
                    Some(sid) => sid,
                    None => {
                        let sid = self.sketches.add(id.clone(), plane_ref);
                        new_sketches.push(sid);
                        if let Some(slot) = self.sketches.sketch_mut(sid) {
                            *slot = built.sketch;
                        }
                        sid
                    }
                };
                self.meta.sketch_ids.insert(id.clone(), sid);
                self.meta.frames.insert(id.clone(), frame);
                self.meta.auto_named.insert(id.clone(), built.auto_named);
                if built.closed_regions == 0 {
                    out.warnings
                        .push(format!("sketch '{id}' tidak punya region tertutup"));
                }
                out.detail = serde_json::json!({
                    "entities": entity_count,
                    "closed_regions": built.closed_regions,
                    "dof": built.dof.dof,
                });
            }
            Op::ConstructAxis { id, by } => {
                let axis = {
                    let lookup = |name: &str| self.body_shape_clone(name);
                    crate::compute::datum::construct_axis(by, &self.datum_ctx(&params, &lookup))?
                };
                out.detail = serde_json::json!({ "axis": format!("axis:{id}"), "origin": axis.origin, "dir": axis.dir });
                self.meta.datum_axes.insert(id.clone(), axis);
            }
            Op::ConstructPoint { id, by } => {
                let (p, warnings) = {
                    let lookup = |name: &str| self.body_shape_clone(name);
                    crate::compute::datum::construct_point(by, &self.datum_ctx(&params, &lookup))?
                };
                out.warnings.extend(warnings);
                out.detail = serde_json::json!({ "point": format!("point:{id}"), "at": p.to_array() });
                self.meta.datum_points.insert(id.clone(), p.to_array());
            }
            Op::Extrude {
                id,
                sketch,
                profile,
                distance,
                direction,
                up_to,
                mode,
                target,
                per_object,
                material,
                outline,
            } => {
                if *per_object && *mode != BodyMode::New {
                    return Err(OpError::invalid("per_object hanya untuk body baru"));
                }
                validate_material(material)?;
                let extent = match up_to {
                    Some(face) => self.up_to_extent(sketch, face, *direction, &params)?,
                    None => extent_for(*direction, eval(distance, &params)?),
                };
                compute::validate_extent(extent)?;

                if *per_object {
                    let (sk, frame) = self.sketch(sketch)?;
                    let ids: HashSet<EntityId> = selection_entities(sk, profile, &params)?;
                    let draw_order = sk.draw_order();
                    let ordered_eids = crate::compute::solid::selection_in_draw_order(sk, &ids);
                    if ordered_eids.is_empty() {
                        return Err(OpError::new(
                            OpErrorCode::ProfileNotClosed,
                            "Tidak ada entitas yang dipilih untuk diekstrusi",
                        ));
                    }
                    let auto_named = self.meta.auto_named.get(sketch.as_str());
                    let mut named_bodies = Vec::with_capacity(ordered_eids.len());
                    for eid in ordered_eids {
                        let is_auto = auto_named.is_some_and(|set| set.contains(&eid));
                        let bname = entity_body_name(id, eid, sk, &draw_order, is_auto);
                        let style = sk
                            .styles
                            .get(eid)
                            .cloned()
                            .unwrap_or_else(ducad_sketch::Style::cad_default);
                        let mat = resolve_material(material, &style);
                        let geo = extrude_single_entity(
                            sk,
                            eid,
                            outline.as_ref(),
                            frame,
                            extent,
                            &params,
                        )?;
                        named_bodies.push((bname, geo, Some(mat)));
                    }
                    out.created
                        .extend(named_bodies.iter().map(|(n, _, _)| n.clone()));
                    if named_bodies.len() == 1 {
                        out.detail = volume_detail(&named_bodies[0].1);
                    } else {
                        let total_vol: f64 = named_bodies
                            .iter()
                            .map(|(_, g, _)| g.shape.volume().abs())
                            .sum();
                        out.detail = serde_json::json!({ "volume": total_vol });
                    }
                    self.exec(Box::new(AddMultipleSolidsCommand::with_materials(
                        "Extrude",
                        named_bodies,
                    )));
                } else if outline.is_some() {
                    let (sk, frame) = self.sketch(sketch)?;
                    let ids: HashSet<EntityId> = selection_entities(sk, profile, &params)?;
                    let ordered_eids = crate::compute::solid::selection_in_draw_order(sk, &ids);
                    let mut geos = Vec::new();
                    for eid in ordered_eids {
                        let geo = extrude_single_entity(
                            sk,
                            eid,
                            outline.as_ref(),
                            frame,
                            extent,
                            &params,
                        )?;
                        geos.push(geo);
                    }
                    let mat = resolve_material_for_selection(material, sk, &ids);
                    self.place_solids_with_material(
                        id,
                        "Extrude",
                        geos,
                        *mode,
                        target.as_deref(),
                        Some(mat),
                        &mut out,
                    )?;
                } else {
                    let (sk, frame) = self.sketch(sketch)?;
                    let ids = profile_entities(sk, profile)?;
                    let pick = profile_pick(profile, &ids, &params)?;
                    let solids = compute::extrude(sk, &pick, frame, extent)?;
                    let geos = solids.into_iter().map(|(_, g)| g).collect();
                    // Material dari entitas yang benar-benar membentuk profil
                    // (untuk `All`/`At`, `ids` di atas kosong).
                    let style_ids = selection_entities(sk, profile, &params)?;
                    let mat = resolve_material_for_selection(material, sk, &style_ids);
                    self.place_solids_with_material(
                        id,
                        "Extrude",
                        geos,
                        *mode,
                        target.as_deref(),
                        Some(mat),
                        &mut out,
                    )?;
                }
            }
            Op::Revolve {
                id,
                sketch,
                profile,
                axis,
                angle_deg,
                mode,
                target,
            } => {
                let (origin, dir) = match axis {
                    AxisSpec::Named(n) => match n.to_ascii_lowercase().as_str() {
                        "u" => (DVec2::ZERO, DVec2::X),
                        "v" => (DVec2::ZERO, DVec2::Y),
                        _ if crate::select::parse_datum_ref(n).is_some() => {
                            // Sumbu datum 3D → garis (u, v) di bidang sketch.
                            let lookup = |name: &str| self.body_shape_clone(name);
                            let ax = crate::compute::datum::axis_by_ref(
                                n,
                                &self.datum_ctx(&params, &lookup),
                            )?;
                            let (_, frame) = self.sketch(sketch)?;
                            crate::datum::axis_in_plane(&ax, frame)?
                        }
                        _ => {
                            return Err(OpError::invalid(format!(
                                "sumbu revolve '{n}' tidak dikenal (pakai \"u\", \"v\", atau \"axis:<id>\")"
                            )))
                        }
                    },
                    AxisSpec::Line { origin, dir } => {
                        let [ox, oy] = eval_arr(origin, &params)?;
                        let [dx, dy] = eval_arr(dir, &params)?;
                        (DVec2::new(ox, oy), DVec2::new(dx, dy))
                    }
                };
                let angle = angle_deg.as_ref().map(|a| eval(a, &params)).transpose()?;
                let geo = {
                    let (sk, frame) = self.sketch(sketch)?;
                    let ids = profile_entities(sk, profile)?;
                    let pick = profile_pick(profile, &ids, &params)?;
                    // Hasil `revolve_profile` (bidang XY) dipetakan ke bidang
                    // sketch oleh `compute::revolve` — berbeda dari GUI lama
                    // yang selalu tinggal di XY.
                    compute::revolve(sk, &pick, frame, origin, dir, angle)?
                };
                self.place_solids(id, "Revolve", vec![geo], *mode, target.as_deref(), &mut out)?;
            }
            Op::Primitive { id, shape, at } => {
                let shape = match shape {
                    PrimitiveSpec::Box { size, centered } => PrimitiveShape::Box {
                        size: eval_arr(size, &params)?,
                        centered: *centered,
                    },
                    PrimitiveSpec::Cylinder { r, h } => PrimitiveShape::Cylinder {
                        r: eval(r, &params)?,
                        h: eval(h, &params)?,
                    },
                    PrimitiveSpec::Sphere { r } => PrimitiveShape::Sphere {
                        r: eval(r, &params)?,
                    },
                    PrimitiveSpec::Cone { r1, r2, h } => PrimitiveShape::Cone {
                        r1: eval(r1, &params)?,
                        r2: eval(r2, &params)?,
                        h: eval(h, &params)?,
                    },
                    PrimitiveSpec::Torus { major, minor } => PrimitiveShape::Torus {
                        major: eval(major, &params)?,
                        minor: eval(minor, &params)?,
                    },
                };
                let geo = compute::primitive(&shape, eval_arr(at, &params)?)?;
                out.detail = volume_detail(&geo);
                self.exec(Box::new(
                    AddSolidCommand::new("Primitif", geo).with_body_name(id.clone()),
                ));
                out.created.push(id.clone());
            }
            Op::Boolean { id, kind, a, b } => {
                let (kind, label) = match kind {
                    BoolKind::Union => (BooleanKind::Union, "Union"),
                    BoolKind::Subtract => (BooleanKind::Subtract, "Subtract"),
                    BoolKind::Intersect => (BooleanKind::Intersect, "Intersect"),
                };
                if a == b {
                    return Err(OpError::invalid(format!(
                        "boolean butuh dua body berbeda (keduanya '{a}')"
                    )));
                }
                let (a_id, a_geo) = self.body(a)?;
                let (b_id, b_geo) = self.body(b)?;
                // Pre-check memblokir (pasti salah, murah): subtract/intersect
                // tanpa irisan bbox. Union tanpa irisan hanya peringatan.
                let blocking = kind != BooleanKind::Union;
                if let Some(w) = crate::diagnose::precheck_boolean(a, b, a_geo, b_geo, blocking)? {
                    out.warnings.push(w);
                }
                let geo = compute::boolean(&a_geo.shape, &b_geo.shape, kind)?;
                out.detail = volume_detail(&geo);
                self.exec(Box::new(BooleanCommand::from_result(
                    label,
                    id.clone(),
                    a_id,
                    b_id,
                    geo,
                )));
                self.meta.consumed.insert(a.clone(), id.clone());
                self.meta.consumed.insert(b.clone(), id.clone());
                out.created.push(id.clone());
                out.removed.extend([a.clone(), b.clone()]);
            }
            Op::Fillet {
                body,
                edges,
                radius,
                ..
            }
            | Op::Chamfer {
                body,
                edges,
                distance: radius,
                ..
            } => {
                let is_fillet = matches!(op, Op::Fillet { .. });
                let r = eval(radius, &params)?;
                let (bid, geo) = self.body(body)?;
                let idx = crate::select::select_edges(&geo.shape, edges)?;
                let pick = EdgePick::Indices(&idx);
                let radius_end = match op {
                    Op::Fillet {
                        radius_end: Some(re),
                        ..
                    } => Some(eval(re, &params)?),
                    _ => None,
                };
                let new_geo = if let Some(r1) = radius_end {
                    compute::advanced::fillet_variable(&geo.shape, &idx, r, r1)?
                } else if is_fillet {
                    compute::fillet(&geo.shape, &pick, r)?
                } else {
                    compute::chamfer(&geo.shape, &pick, r)?
                };
                out.detail = serde_json::json!({ "edges": idx.len(), "volume": new_geo.shape.volume().abs() });
                let label = if is_fillet { "Fillet" } else { "Chamfer" };
                self.exec(Box::new(ReplaceGeometryCommand::new(label, bid, new_geo)));
                out.modified.push(body.clone());
            }
            Op::Shell {
                body,
                remove_faces,
                thickness,
                depth,
                ..
            } => {
                let t = eval(thickness, &params)?;
                let d = match depth {
                    Some(d) => eval(d, &params)?,
                    None => 0.0,
                };
                let (bid, geo) = self.body(body)?;
                let idx = crate::select::select_faces(&geo.shape, remove_faces)?;
                let new_geo = compute::shell(&geo.shape, &FacePick::Indices(&idx), t, d)?;
                out.detail = serde_json::json!({ "faces": idx.len(), "depth": d, "volume": new_geo.shape.volume().abs() });
                self.exec(Box::new(ReplaceGeometryCommand::new("Shell", bid, new_geo)));
                out.modified.push(body.clone());
            }
            Op::Hole {
                body,
                face,
                at,
                at_world,
                spec,
                ..
            } => {
                let (bid, geo) = self.body(body)?;
                let idx = crate::select::select_faces(&geo.shape, face)?;
                let faces = ducad_kernel::enumerate_faces(&geo.shape);
                if idx.len() != 1 || faces[idx[0]].kind != SurfaceKind::Plane {
                    return Err(OpError::invalid(format!(
                        "selector face lubang \"{face}\" harus menghasilkan tepat 1 face planar (cocok {})",
                        idx.len()
                    ))
                    .with_context(serde_json::json!({ "matched": idx.len() })));
                }
                let f = &faces[idx[0]];
                let frame = PlaneFrame::on_face(f.centroid, f.normal);
                let positions = hole_positions(&frame, at, at_world, &params)?;
                let spec = hole_spec(spec, &params)?;
                // Pre-check memblokir: titik di luar face (tanpa apply_hole).
                crate::diagnose::precheck_hole(f, &frame, &positions, !at_world.is_empty())?;
                if !spec.is_through {
                    if let Some(w) =
                        crate::diagnose::hole_depth_warning(geo, &positions, f.normal, spec.depth)
                    {
                        out.warnings.push(w);
                    }
                }
                let new_geo = compute::hole(&geo.shape, &spec, &positions, f.normal)?;
                out.detail = serde_json::json!({
                    "holes": positions.len(),
                    "diameter": spec.diameter,
                    "through": spec.is_through,
                    "volume": new_geo.shape.volume().abs(),
                });
                self.exec(Box::new(ReplaceGeometryCommand::new(
                    "Hole Wizard",
                    bid,
                    new_geo,
                )));
                out.modified.push(body.clone());
            }
            Op::Pattern {
                id,
                body,
                kind,
                merge,
            } => {
                let (bid, geo) = self.body(body)?;
                let (copies, label) = match kind {
                    PatternKind::Linear { count, pitch } => (
                        compute::linear_pattern(
                            &geo.shape,
                            count.map(|c| c as usize),
                            eval_arr(pitch, &params)?,
                        )?,
                        "Linear Pattern 3D",
                    ),
                    PatternKind::Circular {
                        pivot,
                        axis,
                        count,
                        angle_deg,
                    } => {
                        let (pivot, axis) = match axis {
                            PatternAxis::Dir(d) => (eval_arr(pivot, &params)?, eval_arr(d, &params)?),
                            PatternAxis::Datum(src) => {
                                let p = eval_arr(pivot, &params)?;
                                if p.iter().any(|c| *c != 0.0) {
                                    return Err(OpError::invalid(
                                        "pivot tidak dipakai bersama sumbu datum (sumbu datum sudah memuat titiknya)",
                                    )
                                    .with_hint("hapus field pivot, atau pakai axis berupa arah [x,y,z]"));
                                }
                                let lookup = |name: &str| self.body_shape_clone(name);
                                let ax = crate::compute::datum::axis_by_ref(
                                    src,
                                    &self.datum_ctx(&params, &lookup),
                                )?;
                                (ax.origin, ax.dir)
                            }
                        };
                        (
                            compute::circular_pattern(
                                &geo.shape,
                                pivot,
                                axis,
                                *count as usize,
                                eval(angle_deg, &params)?,
                            )?,
                            "Circular Pattern 3D",
                        )
                    }
                    PatternKind::Path { path, count, align } => {
                        let segs = self.path_segments(path, &params)?;
                        (
                            compute::direct::path_pattern(
                                &geo.shape,
                                &segs,
                                *count as usize,
                                *align,
                            )?,
                            "Pattern on Path",
                        )
                    }
                };
                if copies.is_empty() {
                    return Err(OpError::invalid(
                        "pattern tidak menghasilkan salinan (jumlah total minimal 2)",
                    ));
                }
                out.detail = serde_json::json!({ "instances": copies.len() + 1 });
                if *merge {
                    let mut acc = clone_shape(&geo.shape)?;
                    for c in &copies {
                        acc = compute::boolean(&acc, &c.shape, BooleanKind::Union)?.shape;
                    }
                    let merged = compute::finish("Pattern", acc)?;
                    self.exec(Box::new(ReplaceGeometryCommand::new(
                        "Pattern", bid, merged,
                    )));
                    out.modified.push(body.clone());
                } else {
                    let named: Vec<(String, BodyGeometry)> = copies
                        .into_iter()
                        .enumerate()
                        .map(|(k, g)| (format!("{id}.{}", k + 1), g))
                        .collect();
                    out.created.extend(named.iter().map(|(n, _)| n.clone()));
                    self.exec(Box::new(AddMultipleSolidsCommand::new(label, named)));
                }
            }
            Op::Transform {
                id,
                body,
                translate,
                rotate,
                copy,
            } => {
                if translate.is_none() && rotate.is_none() {
                    return Err(OpError::invalid(
                        "transform butuh 'translate' dan/atau 'rotate'",
                    ));
                }
                let (bid, geo) = self.body(body)?;
                let mut shape = clone_shape(&geo.shape)?;
                if let Some(t) = translate {
                    let [x, y, z] = eval_arr(t, &params)?;
                    shape = ducad_kernel::translate_shape(&shape, x, y, z)
                        .map_err(|e| OpError::kernel("Transform", e))?;
                }
                if let Some(r) = rotate {
                    let [px, py, pz] = eval_arr(&r.pivot, &params)?;
                    let [ax, ay, az] = eval_arr(&r.axis, &params)?;
                    if DVec3::new(ax, ay, az).length() < 1e-9 {
                        return Err(OpError::invalid("sumbu rotasi tidak boleh vektor nol"));
                    }
                    let angle = eval(&r.angle_deg, &params)?.to_radians();
                    shape = ducad_kernel::rotate_shape(&shape, (px, py, pz), (ax, ay, az), angle)
                        .map_err(|e| OpError::kernel("Transform", e))?;
                }
                let new_geo = compute::finish("Transform", shape)?;
                self.place_modified(id, body, bid, "Transform", new_geo, *copy, &mut out);
            }
            Op::SetMaterial { id: _, body, material } => {
                let (bid, _) = self.body(body)?;
                let source = resolve_mechanical(material, &self.model.doc.material_library)?;
                self.exec(Box::new(SetBodyMechanicalCommand::new(
                    "Material",
                    bid,
                    Some(source),
                )));
                out.modified.push(body.clone());
            }
            Op::BaseFlange {
                id,
                sketch,
                thickness,
                bend_radius,
                k_factor,
            } => {
                let t = eval(thickness, &params)?;
                let radius = bend_radius
                    .as_ref()
                    .map(|r| eval(r, &params))
                    .transpose()?
                    .unwrap_or(t);
                let (sk, frame) = self.sketch(sketch)?;
                let frame = *frame;
                let mut profiles = compute::resolve_profiles(sk, &ProfilePick::AllRegions)?;
                if profiles.len() != 1 {
                    return Err(OpError::invalid(format!(
                        "sketch '{sketch}' untuk base_flange harus berisi tepat 1 region tertutup (ditemukan {})",
                        profiles.len()
                    )));
                }
                let (outline, cutouts) =
                    compute::sheet_metal::base_from_profile(&profiles.remove(0))?;
                let model = ducad_core::SheetMetalModel {
                    outline,
                    cutouts,
                    thickness: t,
                    default_radius: radius,
                    k_factor: k_factor.unwrap_or(ducad_core::DEFAULT_K_FACTOR),
                    flanges: Vec::new(),
                    bend_table: ducad_core::BendTable::default(),
                };
                let geo = compute::sheet_metal::folded(&model, &frame)?;
                self.exec(Box::new(
                    AddSolidCommand::new("BaseFlange", geo).with_body_name(id.clone()),
                ));
                self.meta.sheet_metal.insert(
                    id.clone(),
                    SheetMetalState {
                        model,
                        frame,
                        unfolded: false,
                    },
                );
                out.created.push(id.clone());
            }
            Op::EdgeFlange {
                id,
                body,
                edges,
                length,
                angle,
                radius,
                relief,
            } => {
                let angle = angle
                    .as_ref()
                    .map(|a| eval(a, &params))
                    .transpose()?
                    .unwrap_or(90.0);
                let length = eval(length, &params)?;
                let radius = radius.as_ref().map(|r| eval(r, &params)).transpose()?;
                let relief = match relief {
                    crate::ops::ReliefSpec::None => ducad_core::ReliefKind::None,
                    crate::ops::ReliefSpec::Rect => ducad_core::ReliefKind::Rect,
                    crate::ops::ReliefSpec::Obround => ducad_core::ReliefKind::Obround,
                };
                self.add_flanges(id, body, edges, relief, "EdgeFlange", |model| {
                    Ok(vec![ducad_core::BendSegment {
                        angle_deg: angle,
                        radius: radius.unwrap_or(model.default_radius),
                        length,
                    }])
                })?;
                out.modified.push(body.clone());
            }
            Op::Hem {
                id,
                body,
                edges,
                length,
                gap,
                up,
            } => {
                let length = eval(length, &params)?;
                let gap = gap.as_ref().map(|g| eval(g, &params)).transpose()?;
                let sign = if *up { 1.0 } else { -1.0 };
                self.add_flanges(id, body, edges, ducad_core::ReliefKind::None, "Hem", |model| {
                    let gap = gap.unwrap_or(model.thickness);
                    if gap < 0.0 {
                        return Err(OpError::invalid(format!("gap hem harus >= 0 (dapat {gap})")));
                    }
                    Ok(vec![ducad_core::BendSegment {
                        angle_deg: 180.0 * sign,
                        radius: gap / 2.0,
                        length,
                    }])
                })?;
                out.modified.push(body.clone());
            }
            Op::Jog {
                id,
                body,
                edges,
                offset,
                length,
                angle,
                radius,
            } => {
                let offset = eval(offset, &params)?;
                let length = eval(length, &params)?;
                let angle = angle
                    .as_ref()
                    .map(|a| eval(a, &params))
                    .transpose()?
                    .unwrap_or(90.0);
                let radius = radius.as_ref().map(|r| eval(r, &params)).transpose()?;
                if !(angle > 0.0 && angle <= 90.0) {
                    return Err(OpError::invalid(format!(
                        "sudut jog harus 0 < sudut <= 90 (dapat {angle})"
                    )));
                }
                self.add_flanges(id, body, edges, ducad_core::ReliefKind::None, "Jog", |model| {
                    let r = radius.unwrap_or(model.default_radius);
                    let a = angle.to_radians();
                    // offset = (2R + t)(1 − cos a) + s·sin a → panjang miring s.
                    let from_bends = (2.0 * r + model.thickness) * (1.0 - a.cos());
                    let slant = (offset.abs() - from_bends) / a.sin();
                    if slant < -1e-9 {
                        return Err(OpError::invalid(format!(
                            "offset jog {offset} mm terlalu kecil untuk radius {r} dan sudut {angle}° (minimum {from_bends:.3} mm)"
                        ))
                        .with_context(serde_json::json!({ "min_offset": from_bends })));
                    }
                    let sign = if offset >= 0.0 { 1.0 } else { -1.0 };
                    Ok(vec![
                        ducad_core::BendSegment {
                            angle_deg: angle * sign,
                            radius: r,
                            length: slant.max(0.0),
                        },
                        ducad_core::BendSegment {
                            angle_deg: -angle * sign,
                            radius: r,
                            length,
                        },
                    ])
                })?;
                out.modified.push(body.clone());
            }
            Op::Unfold { id: _, body } | Op::Fold { id: _, body } => {
                let unfold = matches!(op, Op::Unfold { .. });
                let (bid, _) = self.body(body)?;
                let state = self.sheet_state(body)?.clone();
                if state.unfolded == unfold {
                    return Err(OpError::invalid(format!(
                        "body '{body}' sudah dalam keadaan {}",
                        if unfold { "terbentang" } else { "terlipat" }
                    )));
                }
                let geo = if unfold {
                    compute::sheet_metal::flat(&state.model, &state.frame)?
                } else {
                    compute::sheet_metal::folded(&state.model, &state.frame)?
                };
                self.exec(Box::new(ReplaceGeometryCommand::new(
                    if unfold { "Unfold" } else { "Fold" },
                    bid,
                    geo,
                )));
                if let Some(s) = self.meta.sheet_metal.get_mut(body) {
                    s.unfolded = unfold;
                }
                out.modified.push(body.clone());
            }
            Op::FlatPattern { id, body } => {
                self.body(body)?;
                let state = self.sheet_state(body)?.clone();
                let pattern = state.model.flat_pattern().map_err(OpError::invalid)?;
                let geo = compute::sheet_metal::flat(&state.model, &state.frame)?;
                self.exec(Box::new(
                    AddSolidCommand::new("FlatPattern", geo).with_body_name(id.clone()),
                ));
                out.created.push(id.clone());
                out.detail = serde_json::json!({
                    "flat_area_mm2": crate::inspect::round4(state.model.flat_area()),
                    "bend_lines": pattern.bend_lines.iter().map(|b| serde_json::json!({
                        "flange": b.flange,
                        "a": b.a.map(crate::inspect::round4),
                        "b": b.b.map(crate::inspect::round4),
                        "direction": if b.up { "up" } else { "down" },
                        "angle_deg": b.angle_deg,
                        "radius": b.radius,
                    })).collect::<Vec<_>>(),
                });
            }
            Op::Perforate { .. } | Op::ConvertToSheet { .. } => {
                self.apply_sheet_extra(op, &params, &mut out)?
            }
            Op::StandardPart {
                id,
                standard,
                size,
                length,
                at,
            } => {
                let kind = ducad_core::StandardKind::from_key(standard).ok_or_else(|| {
                    let known: Vec<&str> =
                        ducad_core::StandardKind::ALL.iter().map(|s| s.key()).collect();
                    OpError::invalid(format!(
                        "standar '{standard}' tidak dikenal (pilihan: {})",
                        known.join(", ")
                    ))
                    .with_context(serde_json::json!({ "standards": known }))
                })?;
                let length = length.as_ref().map(|l| eval(l, &params)).transpose()?;
                let part = ducad_core::standard_part(kind, size, length).map_err(|e| {
                    OpError::invalid(e).with_context(serde_json::json!({ "sizes": kind.sizes() }))
                })?;
                let geo = compute::standard::standard_part(&part.shape, eval_arr(at, &params)?)?;
                self.exec(Box::new(
                    AddSolidCommand::new("StandardPart", geo).with_body_name(id.clone()),
                ));
                self.meta
                    .standard_parts
                    .insert(id.clone(), part.designation.clone());
                out.created.push(id.clone());
                out.detail = serde_json::json!({ "designation": part.designation });
            }
            Op::Thread {
                id,
                body,
                face,
                pitch,
                length,
                from_end,
                left_handed,
                cosmetic,
            } => {
                let (bid, geo) = self.body(body)?;
                let picked = crate::select::select_faces(&geo.shape, face)?;
                let faces = ducad_kernel::enumerate_faces(&geo.shape);
                let [index] = picked[..] else {
                    return Err(OpError::invalid(format!(
                        "selector face ulir harus menunjuk tepat 1 face (dapat {})",
                        picked.len()
                    )));
                };
                let info = faces
                    .iter()
                    .find(|f| f.index == index)
                    .ok_or_else(|| OpError::invalid("face ulir tidak ditemukan"))?;
                let (mut start, mut dir, span, major_d) = compute::standard::cylinder_span(info)?;
                let pitch = match pitch.as_ref().map(|p| eval(p, &params)).transpose()? {
                    Some(p) => p,
                    None => compute::standard::coarse_pitch(major_d).ok_or_else(|| {
                        OpError::invalid(format!(
                            "diameter {major_d:.3} mm bukan ukuran ulir kasar ISO M2–M12; isi `pitch`"
                        ))
                    })?,
                };
                let length = length
                    .as_ref()
                    .map(|l| eval(l, &params))
                    .transpose()?
                    .unwrap_or(span);
                if !(length > 0.0 && length <= span + 1e-6) {
                    return Err(OpError::invalid(format!(
                        "panjang ulir {length} mm harus di antara 0 dan panjang silinder {span:.3} mm"
                    ))
                    .with_context(serde_json::json!({ "cylinder_length": span })));
                }
                if *from_end {
                    for a in 0..3 {
                        start[a] += dir[a] * span;
                        dir[a] = -dir[a];
                    }
                }
                if !*cosmetic {
                    let new_geo = compute::standard::thread(
                        &geo.shape,
                        start,
                        dir,
                        major_d,
                        pitch,
                        length,
                        *left_handed,
                    )?;
                    self.exec(Box::new(ReplaceGeometryCommand::new("Thread", bid, new_geo)));
                    out.modified.push(body.clone());
                }
                let designation = format!("M{}x{}", crate::inspect::round4(major_d), pitch);
                self.meta.threads.entry(body.clone()).or_default().push(ThreadNote {
                    id: id.clone(),
                    designation: designation.clone(),
                    length: crate::inspect::round4(length),
                    left_handed: *left_handed,
                    cosmetic: *cosmetic,
                });
                out.detail = serde_json::json!({ "designation": designation, "cosmetic": cosmetic });
            }
            Op::SketchProject {
                id,
                sketch,
                body,
                edges,
                faces,
                mode,
                construction,
            } => {
                let frame = *self.sketch(sketch)?.1;
                let sid = self.meta.sketch_ids.get(sketch).copied().ok_or_else(|| {
                    OpError::new(OpErrorCode::UnknownRef, format!("sketch '{sketch}' tidak dikenal"))
                })?;
                let (_, geo) = self.body(body)?;
                let projected = match mode {
                    crate::ops::ProjectMode::Project => {
                        if edges.is_none() && faces.is_none() {
                            return Err(OpError::invalid(
                                "sketch_project mode project butuh `edges` dan/atau `faces`",
                            )
                            .with_hint("contoh: \"faces\": \">Z\" atau \"edges\": \"of(>Z)\""));
                        }
                        let mut idx = Vec::new();
                        if let Some(sel) = edges {
                            idx.extend(crate::select::select_edges(&geo.shape, sel)?);
                        }
                        if let Some(sel) = faces {
                            let picked = crate::select::select_faces(&geo.shape, sel)?;
                            let infos = ducad_kernel::enumerate_faces(&geo.shape);
                            idx.extend(compute::project::edges_of_faces(&infos, &picked));
                        }
                        idx.sort_unstable();
                        idx.dedup();
                        compute::project::project_edges(&geo.shape, &idx, &frame)
                    }
                    crate::ops::ProjectMode::Intersect => {
                        if edges.is_some() || faces.is_some() {
                            return Err(OpError::invalid(
                                "sketch_project mode intersect tidak memakai `edges`/`faces`",
                            )
                            .with_hint("hapus `edges`/`faces`, atau pakai mode project"));
                        }
                        compute::project::intersect_mesh(&geo.mesh, &frame)
                    }
                };
                if projected.entities.is_empty() {
                    return Err(OpError::new(
                        OpErrorCode::EmptyResult,
                        format!("sketch_project '{id}' tidak menghasilkan entitas pada bidang sketch '{sketch}'"),
                    )
                    .with_context(serde_json::json!({ "warnings": projected.warnings })));
                }
                let existing: HashSet<String> = self
                    .sketches
                    .sketch(sid)
                    .map(|sk| sk.entity_names.values().cloned().collect())
                    .unwrap_or_default();
                let names: Vec<String> = (1..=projected.entities.len())
                    .map(|n| format!("{id}.{n}"))
                    .collect();
                if let Some(dup) = names.iter().find(|n| existing.contains(*n)) {
                    return Err(OpError::new(
                        OpErrorCode::DuplicateId,
                        format!("nama entitas '{dup}' sudah ada di sketch '{sketch}'"),
                    ));
                }
                let Some(original) = self.sketches.sketch(sid).cloned() else {
                    return Err(OpError::new(
                        OpErrorCode::UnknownRef,
                        format!("slot sketch '{sketch}' hilang"),
                    ));
                };
                // Cadangkan dulu supaya rollback batch/verifikasi memulihkannya.
                self.meta.sketch_backups.push((sid, original));
                let count = projected.entities.len();
                if let Some(sk) = self.sketches.sketch_mut(sid) {
                    for (entity, name) in projected.entities.into_iter().zip(names) {
                        let eid = sk.entities.insert(entity.with_construction(*construction));
                        sk.entity_names.insert(eid, name);
                        sk.touch(eid);
                    }
                }
                let closed_regions = self
                    .sketches
                    .sketch(sid)
                    .map(|sk| ducad_sketch::find_closed_regions(sk).len())
                    .unwrap_or(0);
                out.warnings.extend(projected.warnings);
                out.detail = serde_json::json!({
                    "sketch": sketch,
                    "entities": count,
                    "closed_regions": closed_regions,
                });
            }
            Op::Study {
                id: _,
                kind,
                setup,
                thermal,
                modes,
            } => {
                crate::sim::validate_study(
                    self.model,
                    self.meta,
                    &crate::sim::StudyDef {
                        kind: *kind,
                        setup: setup.clone(),
                        thermal: thermal.clone(),
                        modes: *modes,
                    },
                )?;
            }
            Op::Delete { id, body } => {
                let (bid, _) = self.body(body)?;
                self.exec(Box::new(DeleteBodyCommand::new(bid)));
                self.meta.consumed.insert(body.clone(), id.clone());
                out.removed.push(body.clone());
            }
            Op::Rename { id, body, name } => {
                let name = name.trim();
                if name.is_empty() || name.chars().count() > 64 {
                    return Err(OpError::invalid("nama body baru harus 1..64 karakter"));
                }
                let (bid, _) = self.body(body)?;
                if name != body && find_body(self.model, name).is_some() {
                    return Err(OpError::invalid(format!("nama body '{name}' sudah dipakai body lain"))
                        .with_hint("pilih nama lain"));
                }
                self.exec(Box::new(crate::model::RenameBodyCommand::new(bid, name)));
                if name != body {
                    self.meta.consumed.insert(body.clone(), id.clone());
                }
                self.meta.consumed.remove(name);
                out.modified.push(name.to_string());
            }
            Op::Loft {
                id,
                sections,
                mode,
                target,
            } => {
                let mut secs = Vec::with_capacity(sections.len());
                for sid in sections {
                    let (sk, frame) = self.sketch(sid)?;
                    let mut profiles = compute::resolve_profiles(sk, &ProfilePick::AllRegions)?;
                    if profiles.len() != 1 {
                        return Err(OpError::invalid(format!(
                            "sketch penampang loft '{sid}' harus berisi tepat 1 region tertutup (ditemukan {})",
                            profiles.len()
                        )));
                    }
                    secs.push((profiles.remove(0), *frame));
                }
                let geo = compute::advanced::loft(&secs)?;
                out.detail = volume_detail(&geo);
                self.place_solids(id, "Loft", vec![geo], *mode, target.as_deref(), &mut out)?;
            }
            Op::Sweep {
                id,
                sketch,
                profile,
                path,
                mode,
                target,
            } => {
                let segments = match path {
                    SweepPath::Sketch(pid) => {
                        let (psk, pframe) = self.sketch(pid)?;
                        compute::advanced::sketch_path(psk, pframe)?
                    }
                    SweepPath::Points { points } => {
                        let pts = points
                            .iter()
                            .map(|p| eval_arr(p, &params))
                            .collect::<OpResult<Vec<_>>>()?;
                        compute::advanced::points_path(&pts)?
                    }
                };
                let geo = {
                    let (sk, frame) = self.sketch(sketch)?;
                    let ids = profile_entities(sk, profile)?;
                    let pick = profile_pick(profile, &ids, &params)?;
                    let mut profiles = compute::resolve_profiles(sk, &pick)?;
                    if profiles.len() != 1 {
                        return Err(OpError::invalid(format!(
                            "profil sweep harus tepat 1 region (ditemukan {}); pilih dengan 'profile'",
                            profiles.len()
                        )));
                    }
                    compute::advanced::sweep(&profiles.remove(0), frame, &segments)?
                };
                out.detail = volume_detail(&geo);
                self.place_solids(id, "Sweep", vec![geo], *mode, target.as_deref(), &mut out)?;
            }
            Op::Helix {
                id,
                r,
                pitch,
                turns,
                section,
                at,
                axis,
                end_r,
                left_hand,
                mode,
                target,
            } => {
                let shape = match section {
                    HelixSection::Circle { r } => {
                        compute::advanced::HelixShape::Circle(eval(r, &params)?)
                    }
                    HelixSection::Rect { w, h } => {
                        compute::advanced::HelixShape::Rect(eval(w, &params)?, eval(h, &params)?)
                    }
                    HelixSection::Triangle { w, h } => compute::advanced::HelixShape::Triangle(
                        eval(w, &params)?,
                        eval(h, &params)?,
                    ),
                };
                let end_r = end_r.as_ref().map(|e| eval(e, &params)).transpose()?;
                let geo = compute::advanced::helix(
                    eval(r, &params)?,
                    end_r,
                    eval(pitch, &params)?,
                    eval(turns, &params)?,
                    shape,
                    eval_arr(at, &params)?,
                    eval_arr(axis, &params)?,
                    *left_hand,
                )?;
                out.detail = volume_detail(&geo);
                self.place_solids(
                    id,
                    "Helix Thread",
                    vec![geo],
                    *mode,
                    target.as_deref(),
                    &mut out,
                )?;
            }
            Op::OffsetFace { .. }
            | Op::DeleteFace { .. }
            | Op::ReplaceFace { .. }
            | Op::SplitFace { .. }
            | Op::Pipe { .. }
            | Op::Web { .. }
            | Op::Emboss { .. }
            | Op::Align { .. }
            | Op::BoundaryFill { .. }
            | Op::BoundingSolid { .. }
            | Op::Surface { .. }
            | Op::Plastic { .. }
            | Op::PushPull { .. }
            | Op::RevolveFace { .. }
            | Op::RoundVertex { .. }
            | Op::Rib { .. }
            | Op::ResizeEdge { .. }
            | Op::ShellVariable { .. }
            | Op::Adopt { .. } => self.apply_direct(op, &params, &mut out)?,
            Op::Draft {
                body,
                faces,
                angle_deg,
                neutral,
                pull,
                ..
            } => {
                let angle = eval(angle_deg, &params)?;
                let pull = DVec3::from(eval_arr(pull, &params)?);
                let (bid, geo) = self.body(body)?;
                let idx = crate::select::select_faces(&geo.shape, faces)?;
                let n_idx = crate::select::select_faces(&geo.shape, neutral)?;
                let all = ducad_kernel::enumerate_faces(&geo.shape);
                if n_idx.len() != 1 || all[n_idx[0]].kind != SurfaceKind::Plane {
                    return Err(OpError::invalid(format!(
                        "selector bidang netral \"{neutral}\" harus menghasilkan tepat 1 face planar (cocok {})",
                        n_idx.len()
                    )));
                }
                let np = DVec3::from(all[n_idx[0]].centroid);
                let new_geo = compute::advanced::draft(&geo.shape, &idx, np, pull, pull, angle)?;
                out.detail = serde_json::json!({ "faces": idx.len(), "volume": new_geo.shape.volume().abs() });
                self.exec(Box::new(ReplaceGeometryCommand::new(
                    "Draft Angle",
                    bid,
                    new_geo,
                )));
                out.modified.push(body.clone());
            }
            Op::Mirror {
                id,
                body,
                plane,
                copy,
                merge,
            } => {
                let (point, normal) = match plane {
                    MirrorPlane::Named(n) => {
                        let normal = match n.to_ascii_lowercase().as_str() {
                            "xy" | "top" => DVec3::Z,
                            "xz" | "front" => DVec3::Y,
                            "yz" | "right" => DVec3::X,
                            _ => {
                                return Err(OpError::invalid(format!(
                                    "bidang cermin '{n}' tidak dikenal (pakai XY/XZ/YZ atau {{point, normal}})"
                                )))
                            }
                        };
                        (DVec3::ZERO, normal)
                    }
                    MirrorPlane::Custom { point, normal } => (
                        DVec3::from(eval_arr(point, &params)?),
                        DVec3::from(eval_arr(normal, &params)?),
                    ),
                };
                let (bid, geo) = self.body(body)?;
                let mirrored = compute::advanced::mirror(&geo.shape, point, normal)?;
                if *copy && *merge {
                    let merged = compute::boolean(&geo.shape, &mirrored.shape, BooleanKind::Union)?;
                    out.detail = volume_detail(&merged);
                    self.exec(Box::new(ReplaceGeometryCommand::new("Mirror", bid, merged)));
                    out.modified.push(body.clone());
                } else if *copy {
                    out.detail = volume_detail(&mirrored);
                    self.exec(Box::new(
                        AddSolidCommand::new("Mirror", mirrored).with_body_name(id.clone()),
                    ));
                    out.created.push(id.clone());
                } else {
                    out.detail = volume_detail(&mirrored);
                    self.exec(Box::new(ReplaceGeometryCommand::new(
                        "Mirror", bid, mirrored,
                    )));
                    out.modified.push(body.clone());
                }
            }
            Op::Scale {
                id,
                body,
                factor,
                pivot,
                copy,
            } => {
                let f = eval(factor, &params)?;
                let (bid, geo) = self.body(body)?;
                let new_geo = compute::advanced::scale(&geo.shape, eval_arr(pivot, &params)?, f)?;
                out.detail = volume_detail(&new_geo);
                self.place_modified(id, body, bid, "Scale", new_geo, *copy, &mut out);
            }
            Op::Split {
                id,
                body,
                point,
                normal,
                keep,
            } => {
                let p = DVec3::from(eval_arr(point, &params)?);
                let n = DVec3::from(eval_arr(normal, &params)?);
                let (bid, geo) = self.body(body)?;
                let (pos, neg) = compute::advanced::split(&geo.shape, p, n)?;
                let miss = || {
                    OpError::invalid("bidang potong tidak membelah body (salah satu sisi kosong)")
                        .with_hint("periksa 'point' dan 'normal' terhadap bbox body (inspect)")
                };
                match keep {
                    SplitKeep::Both => {
                        let (Some(pos), Some(neg)) = (pos, neg) else {
                            return Err(miss());
                        };
                        out.detail = serde_json::json!({
                            "volume_positive": pos.shape.volume().abs(),
                            "volume_negative": neg.shape.volume().abs(),
                        });
                        self.exec(Box::new(ReplaceGeometryCommand::new(
                            "Split Body",
                            bid,
                            pos,
                        )));
                        self.exec(Box::new(
                            AddSolidCommand::new("Split Body", neg).with_body_name(id.clone()),
                        ));
                        out.modified.push(body.clone());
                        out.created.push(id.clone());
                    }
                    SplitKeep::Positive | SplitKeep::Negative => {
                        let side = if *keep == SplitKeep::Positive {
                            pos
                        } else {
                            neg
                        };
                        let side = side.ok_or_else(miss)?;
                        out.detail = volume_detail(&side);
                        self.exec(Box::new(ReplaceGeometryCommand::new(
                            "Split Body",
                            bid,
                            side,
                        )));
                        out.modified.push(body.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    /// Pasang solid hasil extrude/revolve sesuai `mode`.
    fn place_solids(
        &mut self,
        id: &str,
        label: &'static str,
        geos: Vec<BodyGeometry>,
        mode: BodyMode,
        target: Option<&str>,
        out: &mut OpOutcome,
    ) -> OpResult<()> {
        self.place_solids_with_material(id, label, geos, mode, target, None, out)
    }

    #[allow(clippy::too_many_arguments)]
    fn place_solids_with_material(
        &mut self,
        id: &str,
        label: &'static str,
        mut geos: Vec<BodyGeometry>,
        mode: BodyMode,
        target: Option<&str>,
        material: Option<ducad_core::Material>,
        out: &mut OpOutcome,
    ) -> OpResult<()> {
        match mode {
            BodyMode::New => {
                if target.is_some() {
                    return Err(OpError::invalid(
                        "'target' hanya berlaku untuk mode add/cut",
                    ));
                }
                if let Some(geo) = (geos.len() == 1).then(|| geos.pop()).flatten() {
                    out.detail = volume_detail(&geo);
                    let mut cmd = AddSolidCommand::new(label, geo).with_body_name(id);
                    if let Some(m) = material {
                        cmd = cmd.with_material(m);
                    }
                    self.exec(Box::new(cmd));
                    out.created.push(id.to_string());
                } else {
                    // Urutan deterministik: centroid mesh (x, lalu y, lalu z).
                    geos.sort_by(|a, b| {
                        let (ca, cb) = (
                            ducad_kernel::compute_mesh_centroid(&a.mesh),
                            ducad_kernel::compute_mesh_centroid(&b.mesh),
                        );
                        ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    let named: Vec<(String, BodyGeometry, Option<ducad_core::Material>)> = geos
                        .into_iter()
                        .enumerate()
                        .map(|(k, g)| {
                            (
                                if k == 0 {
                                    id.to_string()
                                } else {
                                    format!("{id}.{}", k + 1)
                                },
                                g,
                                material,
                            )
                        })
                        .collect();
                    out.created.extend(named.iter().map(|(n, _, _)| n.clone()));
                    self.exec(Box::new(AddMultipleSolidsCommand::with_materials(
                        label, named,
                    )));
                }
            }
            BodyMode::Add | BodyMode::Cut => {
                let Some(target) = target else {
                    return Err(OpError::invalid("mode add/cut butuh 'target' (nama body)"));
                };
                if geos.is_empty() {
                    return Err(OpError::new(
                        OpErrorCode::EmptyResult,
                        "tidak ada solid untuk digabung",
                    ));
                }
                // Banyak pemotong → satu tool. Backend truck: tanpa boolean bila
                // terpisah, selain itu union pohon paralel (PLAN_MIGRASI_TRUCK 5.4).
                let tool = if geos.len() == 1 {
                    geos.pop().map(|g| g.shape).unwrap_or_else(KernelShape::empty)
                } else {
                    let tool = ducad_kernel::union_all(geos.into_iter().map(|g| g.shape).collect())
                        .map_err(|e| OpError::kernel("Union", e))?;
                    compute::check_shape("Union", &tool)?;
                    tool
                };
                let (tid, tgeo) = self.body(target)?;
                let kind = if mode == BodyMode::Add {
                    BooleanKind::Union
                } else {
                    BooleanKind::Subtract
                };
                let geo = compute::boolean(&tgeo.shape, &tool, kind)?;
                out.detail = volume_detail(&geo);
                self.exec(Box::new(ReplaceGeometryCommand::new(label, tid, geo)));
                out.modified.push(target.to_string());
            }
        }
        Ok(())
    }
}

/// Ubah spesifikasi material mekanik op menjadi `MaterialSource`, menolak
/// kunci pustaka tak dikenal dan nilai kustom yang tidak fisik.
pub fn resolve_mechanical(
    spec: &crate::ops::MechMaterialSpec,
    custom: &[(String, ducad_core::MechanicalProperties)],
) -> OpResult<ducad_core::MaterialSource> {
    match spec {
        crate::ops::MechMaterialSpec::Key(key) => {
            let source = ducad_core::MaterialSource::Library(key.to_ascii_lowercase());
            if source.resolve(custom).is_some() {
                return Ok(source);
            }
            let mut keys: Vec<String> = custom.iter().map(|(k, _)| k.clone()).collect();
            keys.extend(ducad_core::material_library().iter().map(|m| m.key.to_string()));
            Err(OpError::invalid(format!(
                "material mekanik '{key}' tidak dikenal (pilihan: {})",
                keys.join(", ")
            ))
            .with_context(serde_json::json!({ "material": key, "library": keys })))
        }
        crate::ops::MechMaterialSpec::Custom { custom: props } => {
            let props = ducad_core::MechanicalProperties::from(*props);
            props
                .validate()
                .map_err(|e| OpError::invalid(format!("material kustom tidak valid: {e}")))?;
            Ok(ducad_core::MaterialSource::Custom(props))
        }
    }
}

/// Nama preset material yang dikenal [`resolve_material`].
pub const MATERIAL_PRESETS: &[&str] = &[
    "matte_plastic",
    "glossy_plastic",
    "anodized_aluminum",
    "polished_chrome",
    "translucent_glass",
];

/// Tolak preset tak dikenal — sebelumnya jatuh diam-diam ke material default.
fn validate_material(sel: &MaterialSel) -> OpResult<()> {
    match sel {
        MaterialSel::Preset(name)
            if !MATERIAL_PRESETS.contains(&name.to_ascii_lowercase().as_str()) =>
        {
            Err(OpError::invalid(format!(
                "preset material '{name}' tidak dikenal (pilihan: default, from_style, {})",
                MATERIAL_PRESETS.join(", ")
            ))
            .with_context(serde_json::json!({ "material": name, "presets": MATERIAL_PRESETS })))
        }
        _ => Ok(()),
    }
}

pub fn resolve_material(sel: &MaterialSel, style: &ducad_sketch::Style) -> ducad_core::Material {
    match sel {
        MaterialSel::Default => ducad_core::Material::default(),
        MaterialSel::Preset(name) => match name.to_ascii_lowercase().as_str() {
            "matte_plastic" => ducad_core::Material::matte_plastic(None),
            "glossy_plastic" => ducad_core::Material::glossy_plastic(None),
            "anodized_aluminum" => ducad_core::Material::anodized_aluminum(None),
            "polished_chrome" => ducad_core::Material::polished_chrome(None),
            "translucent_glass" => ducad_core::Material::translucent_glass(None),
            _ => ducad_core::Material::default(),
        },
        MaterialSel::FromStyle => {
            let raw_color = if let Some(ref fill) = style.fill {
                Some(fill.average_color().0)
            } else {
                style
                    .stroke
                    .as_ref()
                    .map(|stroke| stroke.paint.average_color().0)
            };
            match raw_color {
                None => ducad_core::Material::default(),
                Some(mut c) => {
                    c[3] *= style.opacity;
                    if c[3] < 0.99 {
                        ducad_core::Material::translucent_glass(Some(c))
                    } else {
                        ducad_core::Material::matte_plastic(Some(c))
                    }
                }
            }
        }
    }
}

fn resolve_material_for_selection(
    material: &MaterialSel,
    sk: &Sketch,
    ids: &HashSet<EntityId>,
) -> ducad_core::Material {
    match material {
        MaterialSel::Default => ducad_core::Material::default(),
        MaterialSel::Preset(_) => resolve_material(material, &ducad_sketch::Style::cad_default()),
        MaterialSel::FromStyle => {
            let style = crate::compute::solid::selection_style(sk, ids);
            resolve_material(material, &style)
        }
    }
}

/// Nama body per-objek: `<op>.<nama entitas>`, atau `<op>.p<k>` (posisi di
/// draw order) bila entitas tidak bernama atau namanya dibuat otomatis oleh
/// `build_sketch` (`auto_named`).
fn entity_body_name(
    id: &str,
    eid: EntityId,
    sketch: &Sketch,
    draw_order: &[EntityId],
    auto_named: bool,
) -> String {
    match sketch.entity_names.get(&eid) {
        Some(name) if !auto_named => format!("{id}.{name}"),
        _ => {
            let k = draw_order
                .iter()
                .position(|&x| x == eid)
                .map_or(1, |pos| pos + 1);
            format!("{id}.p{k}")
        }
    }
}

fn extrude_single_entity(
    sk: &Sketch,
    eid: EntityId,
    outline: Option<&OutlineSpec>,
    frame: &PlaneFrame,
    extent: ExtrudeExtent,
    params: &Params,
) -> OpResult<BodyGeometry> {
    let width_opt = if let Some(outline_spec) = outline {
        if let Some(ref w) = outline_spec.width {
            let width = eval(w, params)?;
            if width <= 0.0 {
                return Err(OpError::invalid(format!(
                    "lebar outline harus > 0, didapat {width}"
                )));
            }
            Some(width)
        } else {
            let stroke_style = sk
                .styles
                .get(eid)
                .and_then(|s| s.stroke.clone())
                .or_else(|| ducad_sketch::Style::cad_default().stroke)
                .ok_or_else(|| OpError::invalid("Gaya garis bawaan tidak tersedia"))?;
            Some(stroke_style.width_mm)
        }
    } else {
        None
    };
    compute::extrude_single_entity(sk, eid, width_opt, frame, extent)
}

fn volume_detail(geo: &BodyGeometry) -> serde_json::Value {
    serde_json::json!({ "volume": geo.shape.volume().abs() })
}

/// Entitas untuk `ProfileSel::Names`: nama persis atau anaknya (`outline`
/// memilih `outline.top`, `outline.left`, …).
/// Arah extrude JSON → `ExtrudeExtent`. `Symmetric(len)`: len = tebal
/// TOTAL (csg.rs: offset −len/2, panjang len) — sama dengan kontrak JSON.
pub(crate) fn extent_for(direction: ExtrudeDir, d: f64) -> ExtrudeExtent {
    match direction {
        ExtrudeDir::Normal => ExtrudeExtent::Blind(d),
        ExtrudeDir::Reverse => ExtrudeExtent::Blind(-d),
        ExtrudeDir::Symmetric => ExtrudeExtent::Symmetric(d),
    }
}

/// Entitas yang tercakup pilihan profil: nama → entitas bernama itu;
/// `All` → semua entitas non-konstruksi yang terlihat; `At` → batas region
/// di titik itu.
fn selection_entities(
    sk: &Sketch,
    profile: &ProfileSel,
    params: &Params,
) -> OpResult<HashSet<EntityId>> {
    Ok(match profile {
        ProfileSel::Names { .. } => profile_entities(sk, profile)?,
        ProfileSel::All(_) => sk
            .entities
            .iter()
            .filter(|(eid, e)| !e.is_construction() && !sk.is_hidden(*eid))
            .map(|(eid, _)| eid)
            .collect(),
        ProfileSel::At { at } => {
            let [u, v] = eval_arr(at, params)?;
            ducad_sketch::find_region_at_point(sk, DVec2::new(u, v))
                .map(|r| r.entity_ids.into_iter().collect())
                .unwrap_or_default()
        }
    })
}

pub(crate) fn profile_entities(sketch: &Sketch, sel: &ProfileSel) -> OpResult<HashSet<EntityId>> {
    let ProfileSel::Names { names } = sel else {
        return Ok(HashSet::new());
    };
    // Nama eksplisit (`entity_names`) atau nama turunan id untuk entitas
    // tanpa nama — sama dengan `from_sketch::entity_spec_name`, supaya slot
    // GUI yang terikat (ADR 0010) dan slot hasil replay diresolusi sama.
    let all: Vec<(EntityId, String)> = sketch
        .entities
        .keys()
        .map(|id| (id, crate::ops::from_sketch::entity_spec_name(sketch, id)))
        .collect();
    let mut ids = HashSet::new();
    for n in names {
        let prefix = format!("{n}.");
        let before = ids.len();
        ids.extend(
            all.iter()
                .filter(|(_, name)| name == n || name.starts_with(&prefix))
                .map(|(id, _)| *id),
        );
        if ids.len() == before {
            let known: BTreeSet<&str> = all.iter().map(|(_, n)| n.as_str()).collect();
            return Err(OpError::new(
                OpErrorCode::UnknownRef,
                format!("entitas profil '{n}' tidak dikenal (yang ada: {known:?})"),
            ));
        }
    }
    Ok(ids)
}

pub(crate) fn profile_pick<'a>(
    sel: &ProfileSel,
    ids: &'a HashSet<EntityId>,
    params: &Params,
) -> OpResult<ProfilePick<'a>> {
    Ok(match sel {
        ProfileSel::All(_) => ProfilePick::AllRegions,
        ProfileSel::Names { .. } => ProfilePick::Entities(ids),
        ProfileSel::At { at } => {
            let [u, v] = eval_arr(at, params)?;
            ProfilePick::AtPoint(DVec2::new(u, v))
        }
    })
}

/// Posisi lubang dunia: tepat satu dari `at` (lokal pada bidang face) atau
/// `at_world` (diproyeksikan tegak lurus ke bidang face).
fn hole_positions(
    frame: &PlaneFrame,
    at: &[[Num; 2]],
    at_world: &[[Num; 3]],
    params: &Params,
) -> OpResult<Vec<[f64; 3]>> {
    match (at.is_empty(), at_world.is_empty()) {
        (false, true) => at
            .iter()
            .map(|p| {
                let [u, v] = eval_arr(p, params)?;
                Ok(frame.to_world(DVec2::new(u, v)).to_array())
            })
            .collect(),
        (true, false) => at_world
            .iter()
            .map(|p| {
                let w = DVec3::from_array(eval_arr(p, params)?);
                let n = frame.normal_v();
                Ok((w - n * (w - frame.origin_v()).dot(n)).to_array())
            })
            .collect(),
        _ => Err(OpError::invalid(
            "lubang butuh tepat satu dari 'at' atau 'at_world' (tidak kosong)",
        )),
    }
}

/// `HoleSpec` kernel dari spec op lubang (juga dipakai GUI untuk memeriksa
/// apakah lubang wizard bisa dinyatakan sebagai op, ADR 0010).
pub fn hole_spec(
    spec: &HoleSpecRef,
    params: &Params,
) -> OpResult<ducad_core::hole::HoleSpec> {
    use ducad_core::hole::{HoleSpec, IsoMetricThread};
    const THROUGH_DEFAULT_DEPTH: f64 = 20.0;
    let depth = |d: &Option<Num>| -> OpResult<Option<f64>> {
        d.as_ref().map(|n| eval(n, params)).transpose()
    };
    match spec {
        HoleSpecRef::Iso {
            iso,
            kind,
            depth: d,
        } => {
            let thread = IsoMetricThread::all()
                .iter()
                .copied()
                .filter(|t| *t != IsoMetricThread::Custom)
                .find(|t| t.label().eq_ignore_ascii_case(iso))
                .ok_or_else(|| {
                    OpError::invalid(format!(
                        "ukuran ISO '{iso}' tidak dikenal (M2, M2.5, M3, M4, M5, M6, M8, M10, M12)"
                    ))
                })?;
            let kind = hole_kind(*kind);
            let d = depth(d)?;
            let mut s = HoleSpec::for_iso(thread, kind, d.unwrap_or(THROUGH_DEFAULT_DEPTH));
            // `for_iso` memakai kolom clearance_dia untuk Simple/Counterbore/
            // Countersink dan tap_drill untuk Tapped (ducad-core/src/hole.rs).
            s.is_through = d.is_none();
            Ok(s)
        }
        HoleSpecRef::Custom {
            diameter,
            depth: d,
            kind,
            cbore_diameter,
            cbore_depth,
            csink_diameter,
            csink_angle_deg,
            thread_pitch,
        } => {
            let dia = eval(diameter, params)?;
            let d = depth(d)?;
            let mut s = HoleSpec::for_iso(
                IsoMetricThread::Custom,
                hole_kind(*kind),
                d.unwrap_or(THROUGH_DEFAULT_DEPTH),
            );
            s.diameter = dia;
            s.is_through = d.is_none();
            let opt = |n: &Option<Num>, name: &str| -> OpResult<Option<f64>> {
                match n {
                    Some(n) => {
                        let v = eval(n, params)?;
                        if v <= 0.0 {
                            return Err(OpError::invalid(format!(
                                "lubang: '{name}' harus > 0 (dapat {v})"
                            )));
                        }
                        Ok(Some(v))
                    }
                    None => Ok(None),
                }
            };
            if let Some(v) = opt(cbore_diameter, "cbore_diameter")? {
                s.counterbore_diameter = v;
            }
            if let Some(v) = opt(cbore_depth, "cbore_depth")? {
                s.counterbore_depth = v;
            }
            if let Some(v) = opt(csink_diameter, "csink_diameter")? {
                s.countersink_diameter = v;
            }
            if let Some(v) = opt(csink_angle_deg, "csink_angle_deg")? {
                s.countersink_angle_deg = v;
            }
            if let Some(p) = opt(thread_pitch, "thread_pitch")? {
                s.thread_pitch = p;
                // Sama dengan `HoleSpec::for_iso`: ulir efektif = depth - 2 pitch.
                s.thread_depth = (s.depth - 2.0 * p).max(2.0 * p);
            }
            Ok(s)
        }
    }
}

fn hole_kind(kind: HoleKindSpec) -> ducad_core::hole::HoleKind {
    use ducad_core::hole::HoleKind;
    match kind {
        HoleKindSpec::Clearance => HoleKind::Simple,
        HoleKindSpec::Tapped => HoleKind::Tapped,
        HoleKindSpec::Counterbore => HoleKind::Counterbore,
        HoleKindSpec::Countersink => HoleKind::Countersink,
    }
}

/// B0-2 (Step 3): fix bertanda `verified` diuji ulang dengan replay SELURUH
/// `design` (op hilir ikut), bukan hanya op yang gagal. Fix yang membuat op
/// lain gagal ditandai `verified = false` — UI/agent hanya menawarkan yang
/// lolos. `design` = design yang dicoba saat error terjadi.
pub fn reverify_fixes(design: &DesignDoc, e: &mut OpError) {
    if e.fixes.iter().all(|f| !f.verified) {
        return;
    }
    for fix in e.fixes.iter_mut().filter(|f| f.verified) {
        let mut d = DesignDoc {
            fingerprint: String::new(),
            ..design.clone()
        };
        let Some(slot) = d.oplog.iter_mut().find(|o| o.id() == fix.patch.op_id) else {
            continue;
        };
        *slot = fix.patched_op.clone();
        fix.verified = Session::rebuild(d).is_ok();
    }
}

// ---------------------------------------------------------------------
// Session.
// ---------------------------------------------------------------------

impl Session {
    pub fn new() -> Self {
        Self {
            model: ModelDoc::default(),
            model_undo: UndoStack::default(),
            sketches: SketchSet::new(),
            meta: SessionMeta::default(),
            history: Vec::new(),
            redo: Vec::new(),
            proposals: std::collections::VecDeque::new(),
            next_proposal: 1,
        }
    }

    /// Pinjaman state sesi. `pub` supaya tool bersama (`tooling`) bisa
    /// dijalankan lewat jalur yang sama oleh `Session` maupun jembatan live.
    pub fn core(&mut self) -> SessionCore<'_> {
        SessionCore {
            model: &mut self.model,
            model_undo: &mut self.model_undo,
            sketches: &mut self.sketches,
            meta: &mut self.meta,
        }
    }

    /// Jalankan studi `id` dari oplog (hasil di-cache per tanda tangan).
    pub fn run_study(
        &mut self,
        id: &str,
        cancel: &ducad_sim::CancelToken,
    ) -> OpResult<std::sync::Arc<ducad_sim::SimReport>> {
        crate::sim::run_study(&mut self.core(), id, cancel)
    }

    /// Jalankan semua studi di oplog, urut kemunculan.
    pub fn run_all_studies(
        &mut self,
        cancel: &ducad_sim::CancelToken,
    ) -> Vec<(String, OpResult<crate::sim::StudyOutcome>)> {
        crate::sim::run_all_studies(&mut self.core(), cancel)
    }

    /// Segarkan hasil semua studi (tanpa pembatalan) supaya check studi
    /// (`max_stress`, `min_safety_factor`, …) bisa dinilai. Mengembalikan
    /// jumlah studi yang gagal.
    pub fn refresh_studies(&mut self) -> usize {
        self.run_all_studies(&ducad_sim::CancelToken::new())
            .iter()
            .filter(|(_, r)| r.is_err())
            .count()
    }

    /// Jalankan studi `id` jenis apa pun (statik, frekuensi, buckling, termal).
    pub fn run_study_any(
        &mut self,
        id: &str,
        cancel: &ducad_sim::CancelToken,
    ) -> OpResult<crate::sim::StudyOutcome> {
        crate::sim::run_study_any(&mut self.core(), id, cancel)
    }

    pub fn model(&self) -> &ModelDoc {
        &self.model
    }

    /// Ambil alih model sesi (`KernelShape` tidak `Clone`) — dipakai GUI
    /// untuk mengadopsi hasil sesi tanpa menyalin geometri.
    pub fn into_model(self) -> ModelDoc {
        self.model
    }

    pub fn design(&self) -> &DesignDoc {
        &self.meta.design
    }

    pub fn meta(&self) -> &SessionMeta {
        &self.meta
    }

    pub fn sketches(&self) -> &SketchSet {
        &self.sketches
    }

    pub fn body(&self, name: &str) -> OpResult<(BodyId, &BodyGeometry)> {
        body_lookup(&self.model, &self.meta, name)
    }

    pub fn sketch(&self, id: &str) -> OpResult<(&Sketch, &PlaneFrame)> {
        let sid = self.meta.sketch_ids.get(id);
        let frame = self.meta.frames.get(id);
        match (sid.and_then(|s| self.sketches.sketch(*s)), frame) {
            (Some(sk), Some(f)) => Ok((sk, f)),
            _ => Err(OpError::new(
                OpErrorCode::UnknownRef,
                format!("sketch '{id}' tidak dikenal"),
            )),
        }
    }

    pub fn summary(&self) -> Summary {
        summarize_state(&self.model, &self.sketches, &self.meta, None, false, 0)
    }

    /// Jalankan batch op secara atomik.
    pub fn run(&mut self, ops: Vec<Op>, dry_run: bool) -> BatchReport {
        let before = self.meta.design.oplog.len();
        let attempted_ops = ops.clone();
        let mut report = self.core().run(ops, dry_run);
        if let Some(e) = report.error.as_mut() {
            // Fix diuji dengan seluruh batch (op sesudah yang gagal ikut).
            let mut attempted = self.meta.design.clone();
            attempted.oplog.extend(attempted_ops);
            reverify_fixes(&attempted, e);
        }
        if report.committed {
            self.redo.clear();
            if self.meta.design.oplog.len() > before {
                self.push_undo(UndoStep::Truncate(before));
            }
        }
        report
    }

    fn model_state(&self) -> ModelState {
        ModelState {
            params: self.meta.design.params.clone(),
            oplog: self.meta.design.oplog.clone(),
        }
    }

    fn push_undo(&mut self, step: UndoStep) {
        self.history.push(step);
        if self.history.len() > MAX_UNDO_STEPS {
            let excess = self.history.len() - MAX_UNDO_STEPS;
            self.history.drain(..excess);
        }
    }

    /// Ganti sesi ini dengan hasil rebuild `s`, pertahankan riwayat
    /// undo/redo, proposal, dan peringatan.
    fn adopt_rebuilt(&mut self, mut s: Session) {
        s.history = std::mem::take(&mut self.history);
        s.redo = std::mem::take(&mut self.redo);
        s.meta.warnings = std::mem::take(&mut self.meta.warnings);
        s.proposals = std::mem::take(&mut self.proposals);
        s.next_proposal = self.next_proposal;
        *self = s;
    }

    /// Design sesi ini dengan params + oplog dari `state`.
    fn design_with(&self, state: ModelState) -> DesignDoc {
        DesignDoc {
            params: state.params,
            oplog: state.oplog,
            ..self.meta.design.clone()
        }
    }

    /// Bangun sesi dari `base_bodies` + seluruh oplog. Tidak memeriksa
    /// sidik jari.
    fn rebuild(design: DesignDoc) -> OpResult<(Self, BatchReport)> {
        Self::rebuild_with(design, Vec::new())
    }

    /// Seperti [`Session::rebuild`]; `preloaded[i]` (bila ada) dipakai
    /// sebagai geometri `base_bodies[i]` alih-alih membaca STEP-nya lagi.
    /// Memakai cache checkpoint replay ([`replay_cache`]) kecuali dimatikan.
    fn rebuild_with(
        design: DesignDoc,
        preloaded: Vec<Option<KernelShape>>,
    ) -> OpResult<(Self, BatchReport)> {
        if replay_cache::enabled() {
            Self::rebuild_cached(design, preloaded)
        } else {
            Self::rebuild_uncached(design, preloaded)
        }
    }

    /// Sesi berisi `base_bodies` saja; `meta.design` = `design` tanpa oplog.
    fn from_base_bodies(
        design: DesignDoc,
        mut preloaded: Vec<Option<KernelShape>>,
    ) -> OpResult<Self> {
        let mut s = Self::new();
        preloaded.resize_with(design.base_bodies.len(), || None);
        for (nb, pre) in design.base_bodies.iter().zip(preloaded) {
            let shape = match pre {
                Some(shape) => shape,
                None => base_body_shape(nb)?,
            };
            let id = s
                .model
                .doc
                .add_body_with_material(nb.name.clone(), nb.material);
            if let Some(b) = s.model.doc.bodies.get_mut(id) {
                b.visible = nb.visible;
                b.uuid = nb.uuid.clone();
                b.mechanical = nb.mechanical.clone();
            }
            s.model.geometry.insert(id, BodyGeometry::from_shape(shape));
        }
        s.meta.design = DesignDoc {
            oplog: Vec::new(),
            ..design
        };
        Ok(s)
    }

    /// Penimpaan material konfigurasi aktif (setelah semua op).
    fn apply_configuration_materials(&mut self) {
        if let Some(cfg) = self.meta.design.active().cloned() {
            for (body, source) in &cfg.material_overrides {
                if let Some(id) = find_body(&self.model, body) {
                    if let Some(b) = self.model.doc.bodies.get_mut(id) {
                        b.mechanical = Some(source.clone());
                    }
                }
            }
        }
    }

    /// Seperti [`Session::rebuild_with`] tanpa cache (pembanding di tes).
    #[doc(hidden)]
    pub fn replay_uncached(design: DesignDoc) -> OpResult<Self> {
        let (s, _) = Self::rebuild_uncached(design, Vec::new())?;
        Ok(s)
    }

    /// Bangun dari checkpoint terdalam [`replay_cache`] yang cocok, lalu
    /// jalankan sisa op; simpan checkpoint baru di sepanjang jalan.
    fn rebuild_cached(
        design: DesignDoc,
        preloaded: Vec<Option<KernelShape>>,
    ) -> OpResult<(Self, BatchReport)> {
        use std::time::Instant;
        let ops = design.oplog.clone();
        let keys = replay_cache::chain_keys(&design, &ops);
        let hit = replay_cache::lookup(&keys);
        let start = hit.as_ref().map_or(0, |cp| cp.ops_done);
        let mut s = match hit {
            Some(cp) => {
                let mut s = Self::new();
                s.model = cp.model;
                s.sketches = cp.sketches;
                s.meta = SessionMeta {
                    design: DesignDoc {
                        oplog: ops[..start].to_vec(),
                        ..design.clone()
                    },
                    sketch_backups: Vec::new(),
                    ..cp.meta
                };
                s.meta.design.fingerprint = fingerprint(&s.model);
                (s, cp.outcomes)
            }
            None => (Self::from_base_bodies(design.clone(), preloaded)?, Vec::new()),
        };
        let (session, prefix_outcomes) = (&mut s.0, std::mem::take(&mut s.1));
        let rest = ops[start..].to_vec();
        let n_rest = rest.len();
        let mut since = Instant::now();
        let mut observe = |i: usize, core: &SessionCore<'_>, outcomes: &[OpOutcome]| {
            let done = start + i + 1;
            let last = i + 1 == n_rest;
            if !(last || since.elapsed() >= replay_cache::SNAPSHOT_AFTER) {
                return;
            }
            let key = keys[done - 1];
            if !replay_cache::contains(key) {
                let mut all = prefix_outcomes.clone();
                all.extend(outcomes.iter().cloned().map(|mut o| {
                    o.op_index += start;
                    o
                }));
                replay_cache::store(
                    key,
                    replay_cache::Checkpoint {
                        ops_done: done,
                        model: core.model.snapshot(),
                        sketches: core.sketches.clone_without_undo(),
                        meta: core.meta.clone(),
                        outcomes: all,
                    },
                );
            }
            since = Instant::now();
        };
        let mut report = if rest.is_empty() {
            BatchReport {
                committed: true,
                outcomes: Vec::new(),
                error: None,
                summary: session.summary(),
                checks: (!session.meta.design.checks.is_empty()).then(|| {
                    crate::check::run_checks_on(&session.model, &session.meta, &session.meta.design.checks)
                }),
            }
        } else {
            session.core().run_observed(rest, false, |_| (), Some(&mut observe)).0
        };
        for o in &mut report.outcomes {
            o.op_index += start;
        }
        if let Some(e) = report.error.as_mut() {
            e.op_index = e.op_index.map(|i| i + start);
            return Err(e.clone());
        }
        let mut outcomes = prefix_outcomes;
        outcomes.append(&mut report.outcomes);
        report.outcomes = outcomes;
        let mut s = s.0;
        s.apply_configuration_materials();
        Ok((s, report))
    }

    /// Bangun sesi dari `base_bodies` + seluruh oplog tanpa cache.
    fn rebuild_uncached(
        design: DesignDoc,
        preloaded: Vec<Option<KernelShape>>,
    ) -> OpResult<(Self, BatchReport)> {
        let ops = design.oplog.clone();
        let mut s = Self::from_base_bodies(design, preloaded)?;
        let report = s.run(ops, false);
        if let Some(e) = report.error.clone() {
            return Err(e);
        }
        s.apply_configuration_materials();
        Ok((s, report))
    }

    /// Replay penuh `design`. Bila `design.fingerprint` terisi dan hasil
    /// replay tidak menghasilkan sidik jari yang sama → `OplogStale`.
    pub fn replay(design: DesignDoc) -> OpResult<Self> {
        let expected = design.fingerprint.clone();
        let n = design.oplog.len();
        let recorded = design.geometry.clone();
        let (mut s, _) = Self::rebuild(design)?;
        if !expected.is_empty()
            && s.meta.design.fingerprint != expected
            && !same_geometry(&recorded, &body_summary(&s.model))
        {
            return Err(OpError::new(
                OpErrorCode::OplogStale,
                "oplog tidak lagi menghasilkan geometri yang tercatat (sidik jari berbeda)",
            )
            .with_context(
                serde_json::json!({ "expected": expected, "actual": s.meta.design.fingerprint }),
            ));
        }
        // Tanpa riwayat batch asli: tiap op menjadi satu langkah undo.
        s.history = (n.saturating_sub(MAX_UNDO_STEPS)..n)
            .map(UndoStep::Truncate)
            .collect();
        s.redo.clear();
        Ok(s)
    }

    /// Muat berkas `.ducad`. Berkas dengan `design` di-replay; berkas tanpa
    /// `design` (buatan GUI/impor) diadopsi: body-nya menjadi `base_bodies`
    /// dengan oplog kosong, nama ganda dibedakan dengan sufiks `#2`, `#3`.
    pub fn from_file(path: &std::path::Path) -> OpResult<Self> {
        Self::load(path, false)
    }

    /// Seperti [`Session::from_file`], tetapi berkas yang TIDAK basi dan
    /// gagal direproduksi dari oplog → `OplogStale` (bukan adopsi diam-diam).
    /// Dipakai `ducad-cli build` (P10.2).
    pub fn from_file_strict(path: &std::path::Path) -> OpResult<Self> {
        Self::load(path, true)
    }

    fn load(path: &std::path::Path, strict: bool) -> OpResult<Self> {
        let json = std::fs::read_to_string(path).map_err(|e| {
            OpError::new(
                OpErrorCode::Io,
                format!("gagal membaca {}: {e}", path.display()),
            )
        })?;
        Self::load_json(&json, &path.display().to_string(), strict)
    }

    /// Seperti [`Session::from_file`], dari isi berkas `.ducad` di memori.
    pub fn from_json(json: &str) -> OpResult<Self> {
        Self::load_json(json, "<memori>", false)
    }

    /// Seperti [`Session::from_file_strict`], dari isi berkas di memori.
    pub fn from_json_strict(json: &str) -> OpResult<Self> {
        Self::load_json(json, "<memori>", true)
    }

    fn load_json(json: &str, label: &str, strict: bool) -> OpResult<Self> {
        let file = ducad_io::native::deserialize_raw(json).map_err(|e| {
            OpError::new(OpErrorCode::Io, format!("berkas {label} tidak valid: {e:#}"))
        })?;
        let design = file
            .design
            .clone()
            .map(serde_json::from_value::<DesignDoc>)
            .transpose();
        match design {
            Ok(Some(design)) => {
                // Body di berkas dibandingkan dengan sidik jari yang tercatat
                // di `design` saat disimpan. Berbeda → berkas diubah (GUI)
                // setelah op terakhir: jangan replay, adopsi body berkas.
                let keep = DesignDoc {
                    params: design.params.clone(),
                    checks: design.checks.clone(),
                    configurations: design.configurations.clone(),
                    drawings: design.drawings.clone(),
                    brief: design.brief.clone(),
                    release: design.release.clone(),
                    package: design.package.clone(),
                    ..DesignDoc::default()
                };
                let stale_warning = || vec!["oplog_stale".to_string()];
                // Format v4: body turunan tidak membawa STEP — oplog adalah
                // sumber kebenaran. Replay; cache `brep` hanya jaring
                // pengaman bila replay gagal (non-strict).
                if file.bodies.iter().any(|b| b.step.is_none()) {
                    return match Self::replay(design) {
                        Ok(mut s) => {
                            s.adopt_uuids(&file.bodies);
                            Ok(s)
                        }
                        Err(e) if !strict => {
                            let mut w = stale_warning();
                            w.push(format!("replay_failed: {}", e.message));
                            match Self::adopt(file.bodies, keep, w) {
                                Ok(adopted) => {
                                    log::warn!("replay {label} gagal, body diambil dari cache: {}", e.message);
                                    Ok(adopted)
                                }
                                Err(_) => Err(e),
                            }
                        }
                        Err(e) => Err(e),
                    };
                }
                // Body berkas (STEP) dibuat lebih dulu untuk deteksi berkas
                // basi. STEP rusak tidak fatal selama oplog masih bisa
                // me-replay (pembaca toleran, F1.4).
                let adopted = match Self::adopt(file.bodies.clone(), keep.clone(), stale_warning()) {
                    Ok(a) => a,
                    Err(e) => {
                        log::warn!("body STEP {label} tidak terbaca ({}), replay oplog", e.message);
                        let mut s = Self::replay(design)?;
                        s.adopt_uuids(&file.bodies);
                        s.meta.warnings.push(format!("step_unreadable: {}", e.message));
                        return Ok(s);
                    }
                };
                if adopted.meta.design.fingerprint != design.fingerprint {
                    // Sidik jari memuat volume 6 desimal & bbox mesh: berkas
                    // yang disimpan backend kernel LAIN (mis. berkas ≤ 0.5.x)
                    // tidak pernah sama persis. Sebelum membuang oplog,
                    // replay dan bandingkan body dengan toleransi.
                    // Berkas lama tanpa ringkasan geometri: bandingkan replay
                    // dengan body STEP berkas.
                    let mut loose = design.clone();
                    loose.fingerprint.clear();
                    if let Ok(mut s) = Self::replay(loose) {
                        if same_geometry(&body_summary(&adopted.model), &body_summary(&s.model)) {
                            log::info!(
                                "sidik jari {label} berbeda ({} != {}) tetapi replay oplog cocok dengan body berkas dalam toleransi — oplog dipakai",
                                adopted.meta.design.fingerprint,
                                design.fingerprint
                            );
                            s.meta.design.fingerprint = fingerprint(&s.model);
                            s.adopt_uuids(&file.bodies);
                            return Ok(s);
                        }
                    }
                    log::warn!(
                        "oplog basi: sidik jari berkas {} != design {}",
                        adopted.meta.design.fingerprint,
                        design.fingerprint
                    );
                    return Ok(adopted);
                }
                match Self::replay(design) {
                    Ok(mut s) => {
                        s.adopt_uuids(&file.bodies);
                        Ok(s)
                    }
                    Err(e) if e.code == OpErrorCode::OplogStale && !strict => Ok(adopted),
                    Err(e) => Err(e),
                }
            }
            Ok(None) => Self::adopt(file.bodies, DesignDoc::default(), Vec::new()),
            Err(e) => Self::adopt(
                file.bodies,
                DesignDoc::default(),
                vec![format!("design_invalid: {e}")],
            ),
        }
    }

    /// Salin uuid body dari berkas ke body hasil replay (cocok lewat nama),
    /// supaya uuid stabil lintas simpan → muat → simpan.
    fn adopt_uuids(&mut self, bodies: &[NativeBody]) {
        for nb in bodies {
            if let Some(id) = find_body(&self.model, &nb.name) {
                if let Some(b) = self.model.doc.bodies.get_mut(id) {
                    b.uuid = nb.uuid.clone();
                    // Material mekanik yang dipilih di GUI tidak tercatat di
                    // oplog; berkas adalah keadaan terakhirnya.
                    if nb.mechanical.is_some() {
                        b.mechanical = nb.mechanical.clone();
                    }
                }
            }
        }
    }

    /// Sesi dari solid asing (impor STEP gerbang verifikasi): tiap solid
    /// menjadi body dasar bernama `name` dengan STEP otoritatif, oplog
    /// kosong. Solid TIDAK digabung, supaya spec bisa menunjuk body per body.
    pub fn from_foreign_bodies(bodies: Vec<(String, KernelShape)>) -> OpResult<Self> {
        let mut shapes = Vec::with_capacity(bodies.len());
        let mut base_bodies = Vec::with_capacity(bodies.len());
        for (name, shape) in bodies {
            let mut nb = NativeBody {
                name,
                uuid: ducad_core::new_part_uuid(),
                visible: true,
                material: ducad_core::Material::default(),
                mechanical: None,
                step: None,
                brep: None,
                round_history: None,
            };
            nb.ensure_step(&shape)
                .map_err(|e| OpError::new(OpErrorCode::Io, format!("{e:#}")))?;
            shapes.push(Some(shape));
            base_bodies.push(nb);
        }
        let design = DesignDoc {
            base_bodies,
            ..DesignDoc::default()
        };
        let (mut s, _) = Self::rebuild_with(design, shapes)?;
        s.meta.design.fingerprint = fingerprint(&s.model);
        Ok(s)
    }

    /// Mode adopsi: body berkas menjadi `base_bodies`, oplog kosong.
    fn adopt(bodies: Vec<NativeBody>, base: DesignDoc, mut warnings: Vec<String>) -> OpResult<Self> {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut shapes = Vec::with_capacity(bodies.len());
        let mut base_bodies = Vec::with_capacity(bodies.len());
        for mut nb in bodies {
            let n = seen.entry(nb.name.clone()).or_insert(0);
            *n += 1;
            if *n > 1 {
                nb.name = format!("{}#{n}", nb.name);
            }
            let shape = nb
                .resolve_shape(&mut warnings)
                .map_err(|e| OpError::new(OpErrorCode::Io, format!("{e:#}")))?
                .ok_or_else(|| {
                    OpError::new(
                        OpErrorCode::Io,
                        format!(
                            "body '{}' hanya tersimpan sebagai oplog (tanpa STEP/cache yang cocok) \
                             dan oplog tidak bisa di-replay",
                            nb.name
                        ),
                    )
                })?;
            // Body dasar tanpa oplog wajib membawa STEP otoritatif; cache
            // backend tidak boleh jadi satu-satunya salinan geometri.
            nb.ensure_step(&shape)
                .map_err(|e| OpError::new(OpErrorCode::Io, format!("{e:#}")))?;
            nb.brep = None;
            shapes.push(Some(shape));
            base_bodies.push(nb);
        }
        let design = DesignDoc {
            oplog: Vec::new(),
            fingerprint: String::new(),
            base_bodies,
            ..base
        };
        let (mut s, _) = Self::rebuild_with(design, shapes)?;
        s.meta.design.fingerprint = fingerprint(&s.model);
        s.meta.warnings = warnings;
        Ok(s)
    }

    /// Simpan ke `.ducad` v4. Field `sketch`/`front_sketch`/`right_sketch`
    /// hanya untuk tampilan di GUI: gabungan entitas semua sketch pada
    /// bidang standar itu (sketch pada datum/face tidak ditulis). Sumber
    /// kebenaran tetap `design`: semua body sesi adalah hasil replay
    /// `base_bodies` + oplog, jadi ditulis sebagai body turunan (tanpa
    /// STEP, dengan cache `brep`). `base_bodies` membawa STEP-nya sendiri.
    pub fn save(&mut self, path: &std::path::Path) -> OpResult<()> {
        self.save_as(path, true)
    }

    /// Simpan dengan STEP di setiap body (format v2, tanpa cache) supaya
    /// berkas tetap bisa dibuka DUCAD ≤ 0.5.6, yang menolak format v4.
    pub fn save_legacy(&mut self, path: &std::path::Path) -> OpResult<()> {
        self.save_as(path, false)
    }

    fn save_as(&mut self, path: &std::path::Path, derived: bool) -> OpResult<()> {
        self.meta.design.fingerprint = fingerprint(&self.model);
        self.meta.design.geometry = body_summary(&self.model);
        let design = serde_json::to_value(&self.meta.design)
            .map_err(|e| OpError::new(OpErrorCode::Io, format!("gagal serialisasi design: {e}")))?;
        let planes = [PlaneRef::Top, PlaneRef::Front, PlaneRef::Right];
        let display: Vec<Sketch> = planes.iter().map(|p| self.display_sketch(*p)).collect();
        let display_refs: Vec<&Sketch> = display.iter().collect();
        let mut bodies: Vec<(&ducad_core::Body, &KernelShape)> = self
            .model
            .doc
            .bodies
            .iter()
            .filter_map(|(id, b)| Some((b, &self.model.geometry.get(id)?.shape)))
            .collect();
        bodies.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        let exports: Vec<ducad_io::native::ExportBody> = bodies
            .iter()
            .map(|(b, shape)| ducad_io::native::ExportBody {
                name: &b.name,
                uuid: Some(b.uuid.clone()),
                visible: b.visible,
                material: b.material,
                mechanical: b.mechanical.clone(),
                shape,
                round_history: None,
                derived,
            })
            .collect();
        ducad_io::native::save_multi_plane_detailed_with_design(
            path,
            &display_refs,
            &exports,
            Some(&design),
        )
        .map_err(|e| {
            OpError::new(
                OpErrorCode::Io,
                format!("gagal menyimpan {}: {e:#}", path.display()),
            )
        })
    }

    /// Gabungan entitas semua sketch engine pada `plane`. Constraint tidak
    /// ikut (EntityId berubah saat digabung), nama entitas juga tidak:
    /// `Sketch::entity_names` berkunci `EntityId` sehingga serde_json menolak
    /// menyerialisasinya ("key must be a string").
    fn display_sketch(&self, plane: PlaneRef) -> Sketch {
        let mut out = Sketch::default();
        for sid in self.meta.sketch_ids.values() {
            let Some(slot) = self.sketches.get(*sid) else {
                continue;
            };
            if slot.plane != plane {
                continue;
            }
            for e in slot.sketch.entities.values() {
                out.entities.insert(e.clone());
            }
        }
        out
    }

    /// Daftar konfigurasi; berkas tanpa konfigurasi → satu "Default".
    /// "Default" (tanpa penimpaan) selalu ada di urutan pertama.
    pub fn configurations(&self) -> Vec<ducad_core::Configuration> {
        let mut out = vec![ducad_core::Configuration::named(
            ducad_core::DEFAULT_CONFIGURATION,
        )];
        out.extend(self.meta.design.configurations.iter().cloned());
        out
    }

    /// Nama konfigurasi aktif (`"Default"` bila tidak ada).
    pub fn active_configuration(&self) -> &str {
        self.meta
            .design
            .active()
            .map(|c| c.name.as_str())
            .unwrap_or(ducad_core::DEFAULT_CONFIGURATION)
    }

    fn check_configuration(&self, cfg: &ducad_core::Configuration) -> OpResult<()> {
        if !ducad_core::valid_configuration_name(&cfg.name)
            || cfg.name.eq_ignore_ascii_case(ducad_core::DEFAULT_CONFIGURATION)
        {
            return Err(OpError::invalid(format!(
                "configuration name '{}' is not allowed (1-48 chars of letters, digits, space, '_', '-', '.'; \"Default\" is reserved)",
                cfg.name
            )));
        }
        let known: Vec<&str> = self.meta.design.oplog.iter().map(|o| o.id()).collect();
        if let Some(bad) = cfg.suppressed_ops.iter().find(|s| !known.contains(&s.as_str())) {
            return Err(OpError::new(
                OpErrorCode::UnknownRef,
                format!("configuration '{}' suppresses unknown op '{bad}'", cfg.name),
            )
            .with_context(serde_json::json!({ "ops": known })));
        }
        if let Some((k, v)) = cfg.params.iter().find(|(_, v)| !v.is_finite()) {
            return Err(OpError::invalid(format!(
                "configuration '{}': param '{k}' = {v} is not a finite number",
                cfg.name
            )));
        }
        Ok(())
    }

    /// Ganti seluruh daftar konfigurasi (mis. impor design table). Bila
    /// konfigurasi aktif hilang dari daftar, sesi kembali ke "Default".
    pub fn set_configurations(
        &mut self,
        configs: Vec<ducad_core::Configuration>,
    ) -> OpResult<BatchReport> {
        let mut seen = std::collections::BTreeSet::new();
        for c in &configs {
            self.check_configuration(c)?;
            if !seen.insert(c.name.clone()) {
                return Err(OpError::new(
                    OpErrorCode::DuplicateId,
                    format!("configuration '{}' is listed twice", c.name),
                ));
            }
        }
        let active = self
            .meta
            .design
            .active_configuration
            .clone()
            .filter(|a| configs.iter().any(|c| &c.name == a));
        self.swap_rebuilt(DesignDoc {
            configurations: configs,
            active_configuration: active,
            ..self.meta.design.clone()
        })
    }

    /// Tambah/perbarui satu konfigurasi (param digabung ke yang lama) lalu
    /// aktifkan. Dipakai `set_params {configuration}`.
    pub fn set_configuration_params(&mut self, name: &str, params: Params) -> OpResult<BatchReport> {
        if name.eq_ignore_ascii_case(ducad_core::DEFAULT_CONFIGURATION) {
            let mut merged = self.meta.design.params.clone();
            merged.extend(params);
            return self.swap_rebuilt(DesignDoc {
                params: merged,
                active_configuration: None,
                ..self.meta.design.clone()
            });
        }
        let mut configs = self.meta.design.configurations.clone();
        match configs.iter_mut().find(|c| c.name == name) {
            Some(existing) => existing.params.extend(params),
            None => {
                let mut cfg = ducad_core::Configuration::named(name);
                cfg.params = params;
                self.check_configuration(&cfg)?;
                configs.push(cfg);
            }
        }
        self.swap_rebuilt(DesignDoc {
            configurations: configs,
            active_configuration: Some(name.to_string()),
            ..self.meta.design.clone()
        })
    }

    /// Aktifkan konfigurasi `name` (`"Default"` = tanpa penimpaan) dan
    /// replay penuh. Nama tak dikenal → `UnknownRef`.
    pub fn activate_configuration(&mut self, name: &str) -> OpResult<BatchReport> {
        let active = if name.eq_ignore_ascii_case(ducad_core::DEFAULT_CONFIGURATION) {
            None
        } else if self.meta.design.configurations.iter().any(|c| c.name == name) {
            Some(name.to_string())
        } else {
            let known: Vec<String> = self.configurations().into_iter().map(|c| c.name).collect();
            return Err(OpError::new(
                OpErrorCode::UnknownRef,
                format!("configuration '{name}' does not exist (available: {known:?})"),
            )
            .with_context(serde_json::json!({ "configuration": name, "available": known })));
        };
        self.swap_rebuilt(DesignDoc {
            active_configuration: active,
            ..self.meta.design.clone()
        })
    }

    /// Pasang konfigurasi dari berkas ops (`OpFile.configurations`) dan
    /// aktifkan `active` bila diisi. Tanpa konfigurasi → tidak berbuat apa-apa.
    pub fn apply_configuration_specs(
        &mut self,
        specs: &[crate::ops::ConfigurationSpec],
        active: Option<&str>,
    ) -> OpResult<Option<BatchReport>> {
        if specs.is_empty() && active.is_none() {
            return Ok(None);
        }
        let library = self.model.doc.material_library.clone();
        let mut configs = Vec::with_capacity(specs.len());
        for spec in specs {
            let mut cfg = ducad_core::Configuration::named(spec.name.clone());
            cfg.params = spec.params.clone();
            cfg.suppressed_ops = spec.suppressed_ops.clone();
            for (body, material) in &spec.material_overrides {
                cfg.material_overrides
                    .insert(body.clone(), resolve_mechanical(material, &library)?);
            }
            configs.push(cfg);
        }
        let report = self.set_configurations(configs)?;
        if !report.committed {
            return Ok(Some(report));
        }
        match active {
            Some(name) => self.activate_configuration(name).map(Some),
            None => Ok(Some(report)),
        }
    }

    /// Design table CSV semua konfigurasi (tanpa "Default").
    pub fn design_table_csv(&self) -> String {
        ducad_core::design_table_to_csv(&self.meta.design.configurations)
    }

    /// Ganti konfigurasi dari design table CSV. Penimpaan material
    /// konfigurasi bernama sama dipertahankan (CSV tidak memuatnya).
    pub fn import_design_table(&mut self, csv: &str) -> OpResult<BatchReport> {
        let mut configs = ducad_core::design_table_from_csv(csv)
            .map_err(|e| OpError::invalid(format!("design table tidak valid: {e}")))?;
        for cfg in &mut configs {
            if let Some(old) = self
                .meta
                .design
                .configurations
                .iter()
                .find(|c| c.name == cfg.name)
            {
                cfg.material_overrides = old.material_overrides.clone();
            }
        }
        self.set_configurations(configs)
    }

    /// Ganti params DASAR lalu replay penuh; gagal → sesi lama utuh.
    /// Perubahan yang ter-commit menjadi satu langkah undo.
    pub fn set_params(&mut self, p: Params) -> OpResult<BatchReport> {
        let before = self.model_state();
        let changed = before.params != p;
        let report = self.swap_rebuilt(DesignDoc {
            params: p,
            ..self.meta.design.clone()
        })?;
        if report.committed && changed {
            self.redo.clear();
            self.push_undo(UndoStep::Restore(before));
        }
        Ok(report)
    }

    /// Replay `design` di sesi baru; sukses → gantikan sesi ini. Tidak
    /// mencatat langkah undo (pemanggil yang memutuskan).
    fn swap_rebuilt(&mut self, design: DesignDoc) -> OpResult<BatchReport> {
        let attempted = design.clone();
        match Self::rebuild(design) {
            Ok((s, report)) => {
                self.adopt_rebuilt(s);
                Ok(BatchReport {
                    summary: self.summary(),
                    ..report
                })
            }
            Err(mut e) => Ok(BatchReport {
                error: Some({
                    reverify_fixes(&attempted, &mut e);
                    e
                }),
                committed: false,
                outcomes: Vec::new(),
                summary: self.summary(),
                checks: None,
            }),
        }
    }

    /// Jalankan `ops` tanpa mengubah model (batch lalu rollback) dan
    /// kembalikan diff-nya sebagai proposal. Batch yang gagal → error-nya.
    pub fn propose(&mut self, ops: Vec<Op>) -> OpResult<(Proposal, crate::diff::DiffShapes)> {
        let (report, diff, shapes, base_fingerprint) = self.core().propose(ops.clone())?;
        let id = format!("p{}", self.next_proposal);
        self.next_proposal += 1;
        if self.proposals.len() >= MAX_PROPOSALS {
            self.proposals.pop_front();
        }
        self.proposals.push_back(StoredProposal {
            id: id.clone(),
            ops: ops.clone(),
            edit: None,
            base_fingerprint: base_fingerprint.clone(),
        });
        Ok((
            Proposal {
                id,
                ops,
                params: None,
                replace: Vec::new(),
                remove: Vec::new(),
                report,
                diff,
                base_fingerprint,
            },
            shapes,
        ))
    }

    /// Terapkan proposal. Model berubah sejak proposal dibuat → error
    /// `ProposalStale` (proposal tetap disimpan agar bisa dibuang).
    pub fn accept(&mut self, proposal_id: &str) -> BatchReport {
        let Some(pos) = self.proposals.iter().position(|p| p.id == proposal_id) else {
            let known: Vec<String> = self.proposals.iter().map(|p| p.id.clone()).collect();
            return self.failed_report(OpError::new(
                OpErrorCode::UnknownRef,
                format!("proposal '{proposal_id}' tidak dikenal (yang ada: {known:?})"),
            ));
        };
        if self.proposals[pos].base_fingerprint != fingerprint(&self.model) {
            return self.failed_report(
                OpError::new(
                    OpErrorCode::ProposalStale,
                    format!("model berubah sejak proposal '{proposal_id}' dibuat"),
                )
                .with_hint("buat proposal baru dengan propose_ops"),
            );
        }
        let ops = self.proposals[pos].ops.clone();
        let report = match self.proposals[pos].edit.clone() {
            Some((params, replace, remove)) => self.apply_edit(params, &replace, &remove, ops),
            None => self.run(ops, false),
        };
        if report.committed {
            if let Some(pos) = self.proposals.iter().position(|p| p.id == proposal_id) {
                self.proposals.remove(pos);
            }
        }
        report
    }

    /// Design hasil edit atas design sesi ini (lihat [`edit_design`]).
    fn edited_design(
        &self,
        params: Option<&Params>,
        replace: &[ReplaceOp],
        remove: &[String],
        append: &[Op],
    ) -> OpResult<DesignDoc> {
        edit_design(&self.meta.design, params, replace, remove, append)
    }

    /// Edit di tempat (params, ganti/hapus op, tambah op) lalu replay penuh.
    /// Sukses → satu langkah undo yang memulihkan params + oplog sebelumnya.
    fn apply_edit(
        &mut self,
        params: Option<Params>,
        replace: &[ReplaceOp],
        remove: &[String],
        append: Vec<Op>,
    ) -> BatchReport {
        let design = match self.edited_design(params.as_ref(), replace, remove, &append) {
            Ok(d) => d,
            Err(e) => return self.failed_report(e),
        };
        let attempted = design.clone();
        match Self::rebuild(design) {
            Ok((s, report)) => {
                let before = self.model_state();
                self.adopt_rebuilt(s);
                self.redo.clear();
                self.push_undo(UndoStep::Restore(before));
                BatchReport {
                    summary: self.summary(),
                    ..report
                }
            }
            Err(mut e) => {
                reverify_fixes(&attempted, &mut e);
                self.failed_report(with_remove_hint(e, remove))
            }
        }
    }

    /// Ganti satu op di oplog lalu replay penuh; gagal → sesi lama utuh
    /// (P11). Id op tidak dikenal → `UnknownRef`.
    pub fn replace_op(&mut self, id: &str, op: Op) -> OpResult<BatchReport> {
        let replace = vec![ReplaceOp {
            id: id.to_string(),
            op,
        }];
        self.edit_oplog(None, replace, Vec::new(), false)
    }

    /// Edit oplog di tempat: params baru, op diganti (id tetap), dan/atau op
    /// dihapus, lalu replay penuh. Gagal → sesi lama utuh dan `error` di
    /// laporan. `dry_run`: hanya uji replay, `summary` = keadaan usulan.
    /// Id op tidak dikenal → `Err(UnknownRef)`.
    pub fn edit_oplog(
        &mut self,
        params: Option<Params>,
        replace: Vec<ReplaceOp>,
        remove: Vec<String>,
        dry_run: bool,
    ) -> OpResult<BatchReport> {
        // Validasi id lebih dulu agar error referensi menjadi `Err`.
        let design = self.edited_design(params.as_ref(), &replace, &remove, &[])?;
        if !dry_run {
            return Ok(self.apply_edit(params, &replace, &remove, Vec::new()));
        }
        Ok(match Self::rebuild(design) {
            Ok((copy, report)) => BatchReport {
                committed: false,
                summary: copy.summary(),
                ..report
            },
            Err(e) => self.failed_report(with_remove_hint(e, &remove)),
        })
    }

    /// Proposal umum (P11): params baru, penggantian op, dan op tambahan,
    /// diuji dengan replay pada SALINAN sesi; `report.checks` berisi hasil
    /// `design.checks` pada keadaan usulan. Tanpa params/penggantian dan
    /// tanpa checks sama dengan [`Session::propose`].
    pub fn propose_edit(
        &mut self,
        params: Option<Params>,
        replace: Vec<ReplaceOp>,
        append: Vec<Op>,
    ) -> OpResult<(Proposal, crate::diff::DiffShapes)> {
        self.propose_oplog_edit(params, replace, Vec::new(), append)
    }

    /// Seperti [`Session::propose_edit`] plus penghapusan op (`remove`).
    pub fn propose_oplog_edit(
        &mut self,
        params: Option<Params>,
        replace: Vec<ReplaceOp>,
        remove: Vec<String>,
        append: Vec<Op>,
    ) -> OpResult<(Proposal, crate::diff::DiffShapes)> {
        if params.is_none()
            && replace.is_empty()
            && remove.is_empty()
            && self.meta.design.checks.is_empty()
        {
            return self.propose(append);
        }
        let design = self.edited_design(params.as_ref(), &replace, &remove, &append)?;
        let before = crate::diff::snapshot_bodies(&self.model);
        let base_fingerprint = fingerprint(&self.model);
        let (copy, mut report) = Self::rebuild(design).map_err(|e| with_remove_hint(e, &remove))?;
        let after = crate::diff::snapshot_bodies(&copy.model);
        let (diff, shapes, _) = crate::diff::diff_bodies(before, after, true);
        report.committed = false;
        report.summary = copy.summary();
        let id = format!("p{}", self.next_proposal);
        self.next_proposal += 1;
        if self.proposals.len() >= MAX_PROPOSALS {
            self.proposals.pop_front();
        }
        self.proposals.push_back(StoredProposal {
            id: id.clone(),
            ops: append.clone(),
            edit: Some((params.clone(), replace.clone(), remove.clone())),
            base_fingerprint: base_fingerprint.clone(),
        });
        Ok((
            Proposal {
                id,
                ops: append,
                params,
                replace,
                remove,
                report,
                diff,
                base_fingerprint,
            },
            shapes,
        ))
    }

    /// Buang proposal; `false` bila id tidak dikenal.
    pub fn reject(&mut self, proposal_id: &str) -> bool {
        let before = self.proposals.len();
        self.proposals.retain(|p| p.id != proposal_id);
        self.proposals.len() != before
    }

    fn failed_report(&self, e: OpError) -> BatchReport {
        BatchReport {
            committed: false,
            outcomes: Vec::new(),
            error: Some(e),
            summary: self.summary(),
            checks: None,
        }
    }

    /// Ganti seluruh daftar check desain.
    pub fn set_checks(&mut self, checks: Vec<crate::check::CheckItem>) {
        self.meta.design.checks = checks;
    }

    /// Pasang data non-op sebuah `OpFile` (checks + paket aturan, lembar,
    /// brief, susunan paket) sebelum op-nya dijalankan. Field kosong tidak
    /// menimpa apa yang sudah ada di sesi.
    pub fn install_file_data(
        &mut self,
        checks: Vec<crate::check::CheckItem>,
        rule_packs: &[crate::check::RulePackRef],
        drawings: Vec<ducad_io::drawing::DrawingSpec>,
        brief: Option<crate::brief::DesignBrief>,
        package: Option<crate::package::PackageSpec>,
    ) -> OpResult<()> {
        let mut checks = checks;
        for pack in rule_packs {
            checks.extend(crate::check::expand_rule_pack(pack)?);
        }
        if let Some(brief) = &brief {
            brief.validate()?;
        }
        if !checks.is_empty() {
            self.meta.design.checks = checks;
        }
        if !drawings.is_empty() {
            self.meta.design.drawings = drawings;
        }
        if brief.is_some() {
            self.meta.design.brief = brief;
        }
        if package.is_some() {
            self.meta.design.package = package;
        }
        Ok(())
    }

    /// Pasang/ganti brief desain (sudah divalidasi pemanggil).
    pub fn set_brief(&mut self, brief: Option<crate::brief::DesignBrief>) {
        self.meta.design.brief = brief;
    }

    /// Matriks keterlacakan brief terhadap `design.checks`; `None` tanpa brief.
    pub fn traceability(&self) -> Option<crate::brief::Traceability> {
        let brief = self.meta.design.brief.as_ref()?;
        let results = self.run_checks(None).results;
        Some(crate::brief::traceability(brief, &results))
    }

    /// Status rilis (bawaan: draf revisi A) dan tanda tangan desain kini.
    pub fn release(&self) -> (crate::brief::ReleaseInfo, String) {
        (
            self.meta.design.release.clone().unwrap_or_default(),
            crate::brief::release_signature(&self.model, &self.meta.design),
        )
    }

    pub fn set_release(&mut self, release: crate::brief::ReleaseInfo) {
        self.meta.design.release = Some(release);
    }

    /// Pasang/hapus susunan lembar paket.
    pub fn set_package(&mut self, package: Option<crate::package::PackageSpec>) {
        self.meta.design.package = package;
    }

    /// Ganti seluruh lembar gambar tersimpan (mis. dari `OpFile.drawings`).
    pub fn set_drawings(&mut self, drawings: Vec<ducad_io::drawing::DrawingSpec>) {
        self.meta.design.drawings = drawings;
    }

    /// Simpan/ganti satu lembar gambar menurut namanya.
    pub fn save_drawing(&mut self, spec: ducad_io::drawing::DrawingSpec) {
        self.meta.design.upsert_drawing(spec);
    }

    /// Evaluasi `checks` (atau `design.checks` bila `None`).
    pub fn run_checks(
        &self,
        checks: Option<&[crate::check::CheckItem]>,
    ) -> crate::check::CheckSummary {
        let list = checks.unwrap_or(&self.meta.design.checks);
        crate::check::CheckSummary::from_results(crate::check::run_checks_on(
            &self.model,
            &self.meta,
            list,
        ))
    }

    /// Batalkan langkah terakhir (batch op atau edit params/op) lalu replay.
    /// `false` bila tidak ada yang bisa di-undo. Replay gagal → sesi utuh.
    pub fn undo(&mut self) -> OpResult<bool> {
        let Some(step) = self.history.last().cloned() else {
            return Ok(false);
        };
        let current = self.model_state();
        let (state, redo) = match step {
            UndoStep::Truncate(len) => {
                let mut state = current;
                let cut = state.oplog.split_off(len.min(state.oplog.len()));
                (state, RedoStep::Ops(cut))
            }
            UndoStep::Restore(before) => (before, RedoStep::Restore(current)),
        };
        let (s, _) = Self::rebuild(self.design_with(state))?;
        self.adopt_rebuilt(s);
        self.history.pop();
        self.redo.push(redo);
        Ok(true)
    }

    /// Terapkan ulang langkah yang terakhir di-undo.
    pub fn redo(&mut self) -> OpResult<bool> {
        let Some(step) = self.redo.pop() else {
            return Ok(false);
        };
        let rest = std::mem::take(&mut self.redo);
        let result = match &step {
            RedoStep::Ops(ops) => {
                let before = self.meta.design.oplog.len();
                let report = self.core().run(ops.clone(), false);
                match report.error {
                    Some(e) => Err(e),
                    None => {
                        self.push_undo(UndoStep::Truncate(before));
                        Ok(())
                    }
                }
            }
            RedoStep::Restore(after) => {
                let before = self.model_state();
                Self::rebuild(self.design_with(after.clone())).map(|(s, _)| {
                    self.adopt_rebuilt(s);
                    self.push_undo(UndoStep::Restore(before));
                })
            }
        };
        self.redo = rest;
        match result {
            Ok(()) => Ok(true),
            Err(e) => {
                self.redo.push(step);
                Err(e)
            }
        }
    }
}
