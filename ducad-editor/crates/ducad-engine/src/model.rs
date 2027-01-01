//! Fase 3 — jembatan dokumen 3D (`ducad-core::Document`) ke geometri
//! kernel (`ducad-kernel::KernelShape`), plus command undo-able untuk
//! operasi modeling (Extrude, Union/Subtract, Fillet/Chamfer semua tepi,
//! Shell/Hollow, Hapus Body).
//!
//! `ducad-core::Document` sengaja bebas dependensi kernel (lihat komentar
//! di crate itu) — jadi geometri B-rep sungguhan hidup DI LUAR `Document`,
//! di `ModelDoc::geometry`, sebuah `IdMap` berkunci stabil yang dikunci dengan
//! `BodyId` yang SAMA dengan yang dipakai `Document::bodies`. `ModelDoc`
//! itulah target generik `ducad_core::Command<T>` untuk seluruh command
//! di modul ini — bukan `Document` langsung — karena command butuh
//! memutasi keduanya (metadata + geometri) sebagai satu langkah undo.
//!
//! Konsisten dengan `ducad_sketch::DeleteEntities`: `BodyId` TIDAK stabil
//! lintas undo/redo (slotmap tidak menjamin key lama bisa dipakai lagi) —
//! body yang dihapus lalu di-undo muncul kembali dengan id baru. Pemanggil
//! (UI) diharapkan mengosongkan seleksi body setelah operasi destruktif.

use ducad_core::{BodyId, Command, Document};
use ducad_kernel::{self, KernelMesh, KernelShape};
use ducad_core::IdMap;

/// Geometri kernel satu body — pasangan shape B-rep + mesh hasil
/// tessellation-nya (mesh di-cache di sini, bukan dihitung ulang tiap
/// frame render). `edge_dims` (fitur "Tampilkan Semua Ukuran", checkbox
/// ruler properties) di-cache dengan pola yang sama: dihitung SEKALI saat
/// geometri body dibuat/berubah, bukan tiap frame render viewport.
pub struct BodyGeometry {
    pub shape: KernelShape,
    /// `Arc` supaya callback render (yang harus `'static`) bisa memegang
    /// mesh tanpa menyalin vertex tiap frame — dulu seluruh posisi di-clone
    /// per body per frame ke buffer gabungan.
    pub mesh: std::sync::Arc<KernelMesh>,
    /// Sidik jari ISI mesh, dihitung sekali. Kunci cache buffer GPU: dua
    /// body dengan mesh identik berbagi satu buffer dan jadi instance.
    pub mesh_fingerprint: u64,
    /// Kotak batas mesh (sudut minimum dan maksimum), dihitung sekali.
    pub mesh_bounds: [[f32; 3]; 2],
    pub edge_dims: Vec<ducad_kernel::EdgeDimension>,
    pub edge_lines: Vec<([f32; 3], [f32; 3])>,
    pub vertices: Vec<[f32; 3]>,
}

impl BodyGeometry {
    pub fn from_shape(shape: KernelShape) -> Self {
        let mesh = shape.tessellate();
        Self::from_shape_with_mesh(shape, mesh)
    }

    /// Sama seperti `from_shape`, tapi `mesh` SUDAH dihitung sebelumnya
    /// (dipakai `import_worker` di ducad-app: mesh dihitung di thread
    /// latar belakang supaya UI tidak beku, lalu shape dibangun ulang di
    /// UI thread dari teks STEP — lihat pemanggilnya). `edge_dims` dan
    /// `edge_lines` tetap dihitung di sini karena hanya `shape` yang
    /// dikirim balik dari worker, bukan dimensi/garis tepinya.
    pub fn from_shape_with_mesh(shape: KernelShape, mesh: KernelMesh) -> Self {
        let edge_dims = ducad_kernel::edge_dimensions(&shape);
        let edge_lines = ducad_kernel::extract_shape_edges(&shape, Some(&mesh));
        let vertices = ducad_kernel::shape_vertices(&shape)
            .into_iter()
            .map(|(x, y, z)| [x as f32, y as f32, z as f32])
            .collect();
        let mesh_fingerprint = mesh_fingerprint(&mesh);
        let mesh_bounds = mesh_bounds(&mesh);
        Self {
            shape,
            mesh: std::sync::Arc::new(mesh),
            mesh_fingerprint,
            mesh_bounds,
            edge_dims,
            edge_lines,
            vertices,
        }
    }

    /// Buat BodyGeometry langsung dari mesh (misal import STL) tanpa eksplorasi dimensi rusuk B-Rep.
    pub fn from_mesh_direct(shape: KernelShape, mesh: KernelMesh) -> Self {
        let edge_lines = ducad_kernel::extract_shape_edges(&shape, Some(&mesh));
        let vertices = ducad_kernel::shape_vertices(&shape)
            .into_iter()
            .map(|(x, y, z)| [x as f32, y as f32, z as f32])
            .collect();
        let mesh_fingerprint = mesh_fingerprint(&mesh);
        let mesh_bounds = mesh_bounds(&mesh);
        Self {
            shape,
            mesh: std::sync::Arc::new(mesh),
            mesh_fingerprint,
            mesh_bounds,
            edge_dims: Vec::new(),
            edge_lines,
            vertices,
        }
    }
}

impl BodyGeometry {
    /// Salinan murah: shape B-rep dan mesh berbagi data (`Arc`, keduanya
    /// tidak pernah dimutasi setelah dibuat); hanya cache garis/dimensi
    /// tepi yang disalin.
    pub fn snapshot(&self) -> Self {
        Self {
            shape: ducad_kernel::clone_shape(&self.shape).unwrap_or_else(|_| KernelShape::empty()),
            mesh: self.mesh.clone(),
            mesh_fingerprint: self.mesh_fingerprint,
            mesh_bounds: self.mesh_bounds,
            edge_dims: self.edge_dims.clone(),
            edge_lines: self.edge_lines.clone(),
            vertices: self.vertices.clone(),
        }
    }
}

fn mesh_bounds(mesh: &KernelMesh) -> [[f32; 3]; 2] {
    let Some(&first) = mesh.positions.first() else {
        return [[0.0; 3]; 2];
    };
    mesh.positions.iter().fold([first, first], |[mut lo, mut hi], p| {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
        [lo, hi]
    })
}

/// FNV-1a atas bit posisi, normal, dan indeks. Stabil lintas jalan program
/// (bukan `DefaultHasher`), sehingga key cache GPU tidak berubah-ubah.
fn mesh_fingerprint(mesh: &KernelMesh) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |v: u32| {
        for b in v.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    };
    feed(mesh.positions.len() as u32);
    feed(mesh.indices.len() as u32);
    for p in &mesh.positions {
        feed(p[0].to_bits());
        feed(p[1].to_bits());
        feed(p[2].to_bits());
    }
    for n in &mesh.normals {
        feed(n[0].to_bits());
        feed(n[1].to_bits());
        feed(n[2].to_bits());
    }
    for i in &mesh.indices {
        feed(*i);
    }
    h
}

/// Dokumen 3D lengkap: metadata body (`ducad-core::Document`) + geometri
/// kernel-nya, dikunci `BodyId` yang sama. Lihat catatan modul.
#[derive(Default)]
pub struct ModelDoc {
    pub doc: Document,
    pub geometry: IdMap<BodyGeometry>,
}

impl ModelDoc {
    /// Salinan dengan id body yang sama (termasuk penghitung id berikutnya),
    /// sehingga op yang dijalankan di atas salinan menghasilkan id yang sama
    /// dengan op di atas aslinya. Geometri dibagi, lihat
    /// [`BodyGeometry::snapshot`].
    pub fn snapshot(&self) -> Self {
        Self {
            doc: self.doc.clone(),
            geometry: self.geometry.map_ref(BodyGeometry::snapshot),
        }
    }
}

/// Tambah satu body baru dari geometri yang SUDAH dihitung (dry-run sudah
/// selesai di pemanggil — lihat `apply_constraint` di `ducad-app` untuk
/// pola yang sama: hitung dulu, baru masuk undo stack kalau sukses).
pub struct AddSolidCommand {
    label: String,
    /// Nama body bila berbeda dari `label` (engine menamai body dengan id
    /// op pembuatnya). `None` = pakai `label`, perilaku GUI lama.
    body_name: Option<String>,
    pending: Option<BodyGeometry>,
    material: Option<ducad_core::Material>,
    /// Id body: diisi saat `apply` pertama dan DIPERTAHANKAN lintas
    /// undo/redo (lihat `ducad_core::BodyMap`), supaya langkah berikutnya
    /// yang merujuk body ini tetap berlaku setelah redo.
    id: Option<BodyId>,
    /// Metadata body saat di-undo (nama, material, UUID, visibilitas) agar
    /// redo memulihkan body yang sama persis, bukan body baru.
    stash: Option<ducad_core::Body>,
}

impl AddSolidCommand {
    pub fn new(label: impl Into<String>, geometry: BodyGeometry) -> Self {
        Self {
            label: label.into(),
            body_name: None,
            pending: Some(geometry),
            material: None,
            id: None,
            stash: None,
        }
    }

    /// Beri body nama sendiri; `label` tetap menjadi nama command (undo).
    pub fn with_body_name(mut self, name: impl Into<String>) -> Self {
        self.body_name = Some(name.into());
        self
    }

    /// Terapkan material tertentu pada body baru.
    pub fn with_material(mut self, material: ducad_core::Material) -> Self {
        self.material = Some(material);
        self
    }
}

impl Command<ModelDoc> for AddSolidCommand {
    fn name(&self) -> &str {
        &self.label
    }

    fn apply(&mut self, model: &mut ModelDoc) {
        if let Some(geo) = self.pending.take() {
            let id = match (self.id, self.stash.take()) {
                (Some(id), Some(body)) => {
                    model.doc.insert_body_with_id(id, body);
                    id
                }
                _ => {
                    let name = self.body_name.clone().unwrap_or_else(|| self.label.clone());
                    if let Some(mat) = self.material {
                        model.doc.add_body_with_material(name, mat)
                    } else {
                        model.doc.add_body(name)
                    }
                }
            };
            model.geometry.insert(id, geo);
            self.id = Some(id);
        }
    }

    fn revert(&mut self, model: &mut ModelDoc) {
        if let Some(id) = self.id {
            self.stash = model.doc.bodies.remove(id);
            if let Some(geo) = model.geometry.remove(id) {
                self.pending = Some(geo);
            }
        }
    }
}

/// Tambah beberapa body baru sekaligus dalam 1 langkah undo/redo (dipakai oleh Pattern 3D dan per_object).
pub struct AddMultipleSolidsCommand {
    label: String,
    pending: Option<Vec<(String, BodyGeometry, Option<ducad_core::Material>)>>,
    ids: Option<Vec<BodyId>>,
    /// Body yang dicabut saat undo, dengan id-nya, untuk redo yang identik.
    stash: Vec<(BodyId, ducad_core::Body, BodyGeometry)>,
}

impl AddMultipleSolidsCommand {
    pub fn new(label: impl Into<String>, bodies: Vec<(String, BodyGeometry)>) -> Self {
        let with_mats = bodies.into_iter().map(|(n, g)| (n, g, None)).collect();
        Self {
            label: label.into(),
            pending: Some(with_mats),
            ids: None,
            stash: Vec::new(),
        }
    }

    pub fn with_materials(
        label: impl Into<String>,
        bodies: Vec<(String, BodyGeometry, Option<ducad_core::Material>)>,
    ) -> Self {
        Self {
            label: label.into(),
            pending: Some(bodies),
            ids: None,
            stash: Vec::new(),
        }
    }

    pub fn created_ids(&self) -> &[BodyId] {
        self.ids.as_deref().unwrap_or(&[])
    }
}

impl Command<ModelDoc> for AddMultipleSolidsCommand {
    fn name(&self) -> &str {
        &self.label
    }

    fn apply(&mut self, model: &mut ModelDoc) {
        if !self.stash.is_empty() {
            // Redo: pasang kembali body yang sama pada id yang sama.
            let mut created = Vec::with_capacity(self.stash.len());
            for (id, body, geo) in std::mem::take(&mut self.stash) {
                model.doc.insert_body_with_id(id, body);
                model.geometry.insert(id, geo);
                created.push(id);
            }
            self.ids = Some(created);
            return;
        }
        if let Some(items) = self.pending.take() {
            let mut created = Vec::with_capacity(items.len());
            for (name, geo, mat) in items {
                let id = if let Some(m) = mat {
                    model.doc.add_body_with_material(name, m)
                } else {
                    model.doc.add_body(name)
                };
                model.geometry.insert(id, geo);
                created.push(id);
            }
            self.ids = Some(created);
        }
    }

    fn revert(&mut self, model: &mut ModelDoc) {
        if let Some(ids) = self.ids.take() {
            let mut stash = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(body) = model.doc.bodies.remove(id) {
                    if let Some(geo) = model.geometry.remove(id) {
                        stash.push((id, body, geo));
                    }
                }
            }
            self.stash = stash;
        }
    }
}

/// Ganti geometri SATU body yang sudah ada dengan hasil baru (dipakai
/// Fillet/Chamfer semua tepi, Shell/Hollow) — `BodyId` tetap sama, cuma
/// isinya ditukar. `apply`/`revert` sengaja identik: keduanya cuma
/// menukar geometri yang tersimpan di `pending` dengan yang ada di peta
/// (`IdMap::insert` mengembalikan nilai lama), jadi memanggilnya
/// dua kali berturut-turut kembali ke keadaan semula — pas untuk
/// apply/revert/redo yang simetris.
pub struct ReplaceGeometryCommand {
    label: &'static str,
    id: BodyId,
    pending: Option<BodyGeometry>,
}

impl ReplaceGeometryCommand {
    pub fn new(label: &'static str, id: BodyId, new_geometry: BodyGeometry) -> Self {
        Self {
            label,
            id,
            pending: Some(new_geometry),
        }
    }

    fn swap(&mut self, model: &mut ModelDoc) {
        if let Some(incoming) = self.pending.take() {
            if let Some(previous) = model.geometry.insert(self.id, incoming) {
                self.pending = Some(previous);
            }
        }
    }
}

impl Command<ModelDoc> for ReplaceGeometryCommand {
    fn name(&self) -> &str {
        self.label
    }
    fn apply(&mut self, model: &mut ModelDoc) {
        self.swap(model);
    }
    fn revert(&mut self, model: &mut ModelDoc) {
        self.swap(model);
    }
}

/// Ganti material SATU body yang sudah ada (Matte Plastic, Glossy Plastic, Anodized Aluminum, Chrome, Glass, Custom).
/// Mendukung undo/redo simetris.
pub struct SetBodyMaterialCommand {
    label: &'static str,
    id: BodyId,
    pending: Option<ducad_core::Material>,
}

/// Ganti nama satu body (apply/revert menukar nama). Dipakai GUI agar body
/// yang dirujuk op oplog punya nama unik (ADR 0010).
pub struct RenameBodyCommand {
    id: BodyId,
    pending: Option<String>,
}

impl RenameBodyCommand {
    pub fn new(id: BodyId, name: impl Into<String>) -> Self {
        Self {
            id,
            pending: Some(name.into()),
        }
    }

    fn swap(&mut self, model: &mut ModelDoc) {
        if let Some(incoming) = self.pending.take() {
            if let Some(body) = model.doc.bodies.get_mut(self.id) {
                let previous = std::mem::replace(&mut body.name, incoming);
                self.pending = Some(previous);
                model.doc.dirty = true;
            }
        }
    }
}

impl Command<ModelDoc> for RenameBodyCommand {
    fn name(&self) -> &str {
        "Rename body"
    }
    fn apply(&mut self, model: &mut ModelDoc) {
        self.swap(model);
    }
    fn revert(&mut self, model: &mut ModelDoc) {
        self.swap(model);
    }
}

impl SetBodyMaterialCommand {
    pub fn new(label: &'static str, id: BodyId, material: ducad_core::Material) -> Self {
        Self {
            label,
            id,
            pending: Some(material),
        }
    }

    fn swap(&mut self, model: &mut ModelDoc) {
        if let Some(incoming) = self.pending.take() {
            if let Some(body) = model.doc.bodies.get_mut(self.id) {
                let previous = std::mem::replace(&mut body.material, incoming);
                self.pending = Some(previous);
                model.doc.dirty = true;
            }
        }
    }
}

impl Command<ModelDoc> for SetBodyMaterialCommand {
    fn name(&self) -> &str {
        self.label
    }
    fn apply(&mut self, model: &mut ModelDoc) {
        self.swap(model);
    }
    fn revert(&mut self, model: &mut ModelDoc) {
        self.swap(model);
    }
}

/// Ganti material MEKANIK satu body (P16, `Op::SetMaterial`). Simetris
/// seperti [`SetBodyMaterialCommand`]: apply/revert menukar nilai.
pub struct SetBodyMechanicalCommand {
    label: &'static str,
    id: BodyId,
    pending: Option<Option<ducad_core::MaterialSource>>,
}

impl SetBodyMechanicalCommand {
    pub fn new(
        label: &'static str,
        id: BodyId,
        mechanical: Option<ducad_core::MaterialSource>,
    ) -> Self {
        Self {
            label,
            id,
            pending: Some(mechanical),
        }
    }

    fn swap(&mut self, model: &mut ModelDoc) {
        if let Some(incoming) = self.pending.take() {
            if let Some(body) = model.doc.bodies.get_mut(self.id) {
                let previous = std::mem::replace(&mut body.mechanical, incoming);
                self.pending = Some(previous);
                model.doc.dirty = true;
            }
        }
    }
}

impl Command<ModelDoc> for SetBodyMechanicalCommand {
    fn name(&self) -> &str {
        self.label
    }
    fn apply(&mut self, model: &mut ModelDoc) {
        self.swap(model);
    }
    fn revert(&mut self, model: &mut ModelDoc) {
        self.swap(model);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BooleanKind {
    Union,
    Subtract,
    /// Irisan (cuma volume yang tumpang tindih) — Fase 8, lewat
    /// `ducad_kernel::intersect`.
    Intersect,
}

/// Sebelum di-apply: hasil sudah dihitung (dry-run), siap dipasang.
/// Setelah di-apply: body A & B sudah lenyap dari `ModelDoc`, datanya
/// (untuk revert) disimpan di sini.
#[allow(clippy::large_enum_variant)]
enum BooleanState {
    Pending(BodyGeometry),
    Applied {
        result_id: BodyId,
        a_body: ducad_core::Body,
        a_geo: BodyGeometry,
        b_body: ducad_core::Body,
        b_geo: BodyGeometry,
    },
}

/// Union/Subtract/Intersect dua body jadi satu body hasil — A & B dihapus,
/// hasil masuk sebagai body baru.
pub struct BooleanCommand {
    label: &'static str,
    result_name: String,
    a: BodyId,
    b: BodyId,
    /// Id body hasil dari `apply` pertama; redo memakainya lagi.
    result_id: Option<BodyId>,
    state: Option<BooleanState>,
}

impl BooleanCommand {
    /// Command dari hasil boolean yang SUDAH dihitung pemanggil (mis.
    /// `Session`, yang butuh kode `OpError` asli dari `compute::boolean`).
    pub fn from_result(
        label: &'static str,
        result_name: impl Into<String>,
        a: BodyId,
        b: BodyId,
        result: BodyGeometry,
    ) -> Self {
        Self {
            label,
            result_name: result_name.into(),
            a,
            b,
            result_id: None,
            state: Some(BooleanState::Pending(result)),
        }
    }

    /// Hitung hasil boolean SEKARANG (dry-run) — mengembalikan `Err` kalau
    /// salah satu body tak ada geometrinya atau operasi kernel gagal,
    /// tanpa menyentuh `model` sama sekali.
    pub fn try_new(
        model: &ModelDoc,
        kind: BooleanKind,
        label: &'static str,
        result_name: impl Into<String>,
        a: BodyId,
        b: BodyId,
    ) -> Result<Self, String> {
        let geo_a = model.geometry.get(a).ok_or("Body A tidak ditemukan")?;
        let geo_b = model.geometry.get(b).ok_or("Body B tidak ditemukan")?;
        // Satu implementasi dengan Session (P0.8): `compute::boolean` juga
        // memeriksa validitas & volume hasil.
        let result_geo = crate::compute::boolean(&geo_a.shape, &geo_b.shape, kind).map_err(|e| {
            let own = format!("{label} gagal: ");
            if e.message.starts_with(&own) {
                e.message
            } else {
                format!("{own}{}", e.message)
            }
        })?;
        Ok(Self {
            label,
            result_name: result_name.into(),
            a,
            b,
            result_id: None,
            state: Some(BooleanState::Pending(result_geo)),
        })
    }
}

impl Command<ModelDoc> for BooleanCommand {
    fn name(&self) -> &str {
        self.label
    }

    fn apply(&mut self, model: &mut ModelDoc) {
        let Some(BooleanState::Pending(_)) = &self.state else {
            return;
        };
        let Some(BooleanState::Pending(result_geo)) = self.state.take() else {
            unreachable!()
        };
        let (Some(a_body), Some(a_geo), Some(b_body), Some(b_geo)) = (
            model.doc.bodies.remove(self.a),
            model.geometry.remove(self.a),
            model.doc.bodies.remove(self.b),
            model.geometry.remove(self.b),
        ) else {
            return;
        };
        let result_id = match self.result_id {
            Some(id) => {
                model.doc.insert_body_with_id(
                    id,
                    ducad_core::Body::new(self.result_name.clone(), ducad_core::Material::default()),
                );
                id
            }
            None => model.doc.add_body(self.result_name.clone()),
        };
        self.result_id = Some(result_id);
        // Hasil boolean mewarisi material mekanik body target (P16).
        if let Some(body) = model.doc.bodies.get_mut(result_id) {
            body.mechanical = a_body.mechanical.clone();
        }
        model.geometry.insert(result_id, result_geo);
        self.state = Some(BooleanState::Applied {
            result_id,
            a_body,
            a_geo,
            b_body,
            b_geo,
        });
    }

    fn revert(&mut self, model: &mut ModelDoc) {
        let Some(BooleanState::Applied { .. }) = &self.state else {
            return;
        };
        let Some(BooleanState::Applied {
            result_id,
            a_body,
            a_geo,
            b_body,
            b_geo,
        }) = self.state.take()
        else {
            unreachable!()
        };
        model.doc.bodies.remove(result_id);
        let result_geo = model.geometry.remove(result_id);

        // Id A/B dipertahankan (`BodyMap` berkunci stabil): instance
        // assembly, seleksi, dan langkah undo lain yang memegang id itu
        // tetap sah setelah undo.
        model.doc.insert_body_with_id(self.a, a_body);
        model.geometry.insert(self.a, a_geo);
        model.doc.insert_body_with_id(self.b, b_body);
        model.geometry.insert(self.b, b_geo);

        if let Some(result_geo) = result_geo {
            self.state = Some(BooleanState::Pending(result_geo));
        }
    }
}

/// Hapus satu body (undo-able).
pub struct DeleteBodyCommand {
    id: BodyId,
    stash: Option<(ducad_core::Body, BodyGeometry)>,
}

impl DeleteBodyCommand {
    pub fn new(id: BodyId) -> Self {
        Self { id, stash: None }
    }
}

impl Command<ModelDoc> for DeleteBodyCommand {
    fn name(&self) -> &str {
        "Hapus Body"
    }
    fn apply(&mut self, model: &mut ModelDoc) {
        let (Some(body), Some(geo)) = (model.doc.bodies.remove(self.id), model.geometry.remove(self.id)) else {
            return;
        };
        self.stash = Some((body, geo));
    }
    fn revert(&mut self, model: &mut ModelDoc) {
        if let Some((body, geo)) = self.stash.take() {
            model.doc.insert_body_with_id(self.id, body);
            model.geometry.insert(self.id, geo);
        }
    }
}

/// Isi varian `Applied` di-`Box` terpisah: `BodyGeometry` menyimpan
/// `KernelShape` + `KernelMesh` sehingga varian itu jauh lebih besar dari
/// `Pending`, dan enum tanpa box akan memakai ukuran varian terbesar untuk
/// SETIAP nilai (termasuk yang masih `Pending`).
struct SplitBodyApplied {
    orig_body: ducad_core::Body,
    orig_geo: BodyGeometry,
    result_ids: Vec<BodyId>,
    result_names: Vec<String>,
}

enum SplitBodyState {
    /// Body hasil yang menunggu dipasang; `Some(ids)` = id dari apply
    /// sebelumnya (redo memakai id yang sama).
    Pending(Vec<(String, BodyGeometry)>, Option<Vec<BodyId>>),
    Applied(Box<SplitBodyApplied>),
}

/// Split satu body menjadi N body terpisah (biasanya 2 body).
/// Body sumber dihapus, dan N body hasil ditambahkan ke `ModelDoc`.
/// Mendukung penuh Undo / Redo.
pub struct SplitBodyCommand {
    label: &'static str,
    target_id: BodyId,
    state: Option<SplitBodyState>,
}

impl SplitBodyCommand {
    pub fn new(
        target_id: BodyId,
        result_bodies: Vec<(String, BodyGeometry)>,
    ) -> Self {
        Self {
            label: "Split Body",
            target_id,
            state: Some(SplitBodyState::Pending(result_bodies, None)),
        }
    }

    /// ID body hasil yang baru saja dibuat oleh command ini.
    pub fn result_ids(&self) -> &[BodyId] {
        if let Some(SplitBodyState::Applied(applied)) = &self.state {
            &applied.result_ids
        } else {
            &[]
        }
    }
}

impl Command<ModelDoc> for SplitBodyCommand {
    fn name(&self) -> &str {
        self.label
    }

    fn apply(&mut self, model: &mut ModelDoc) {
        let Some(SplitBodyState::Pending(..)) = &self.state else {
            return;
        };
        let Some(SplitBodyState::Pending(new_bodies, prev_ids)) = self.state.take() else {
            unreachable!()
        };
        let (Some(orig_body), Some(orig_geo)) = (
            model.doc.bodies.remove(self.target_id),
            model.geometry.remove(self.target_id),
        ) else {
            return;
        };

        let mut result_ids = Vec::with_capacity(new_bodies.len());
        let mut result_names = Vec::with_capacity(new_bodies.len());

        for (i, (name, geo)) in new_bodies.into_iter().enumerate() {
            let id = match prev_ids.as_ref().and_then(|ids| ids.get(i).copied()) {
                Some(id) => {
                    model.doc.insert_body_with_id(
                        id,
                        ducad_core::Body::new(name.clone(), ducad_core::Material::default()),
                    );
                    id
                }
                None => model.doc.add_body(name.clone()),
            };
            if let Some(body) = model.doc.bodies.get_mut(id) {
                body.mechanical = orig_body.mechanical.clone();
            }
            model.geometry.insert(id, geo);
            result_ids.push(id);
            result_names.push(name);
        }

        self.state = Some(SplitBodyState::Applied(Box::new(SplitBodyApplied {
            orig_body,
            orig_geo,
            result_ids,
            result_names,
        })));
    }

    fn revert(&mut self, model: &mut ModelDoc) {
        let Some(SplitBodyState::Applied(_)) = &self.state else {
            return;
        };
        let Some(SplitBodyState::Applied(applied)) = self.state.take() else {
            unreachable!()
        };
        let SplitBodyApplied {
            orig_body,
            orig_geo,
            result_ids,
            result_names,
        } = *applied;

        let mut pending = Vec::with_capacity(result_ids.len());
        for (id, name) in result_ids.iter().copied().zip(result_names) {
            model.doc.bodies.remove(id);
            if let Some(geo) = model.geometry.remove(id) {
                pending.push((name, geo));
            }
        }

        // Kembalikan body awal pada id semula.
        model.doc.insert_body_with_id(self.target_id, orig_body);
        model.geometry.insert(self.target_id, orig_geo);

        self.state = Some(SplitBodyState::Pending(pending, Some(result_ids)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ducad_kernel::Profile;
    #[test]
    fn test_split_body_command_undo_redo() {
        let mut model = ModelDoc::default();
        let circle_profile = Profile::Circle { center: (0.0, 0.0), radius: 10.0 };
        let shape = ducad_kernel::extrude_profile(&circle_profile, 40.0).unwrap();
        let initial_id = model.doc.add_body("Original Cylinder");
        model.geometry.insert(initial_id, BodyGeometry::from_shape(shape));

        assert_eq!(model.doc.bodies.len(), 1);

        // Split via kernel
        let orig_shape = &model.geometry.get(initial_id).unwrap().shape;
        let mut parts = ducad_kernel::split_body(
            orig_shape,
            glam::DVec3::new(0.0, 0.0, 20.0),
            glam::DVec3::new(0.0, 0.0, 1.0),
        )
        .unwrap();
        assert_eq!(parts.len(), 2);

        let p2 = parts.pop().unwrap();
        let p1 = parts.pop().unwrap();
        let result_bodies = vec![
            ("Original Cylinder (Bagian 1)".to_string(), BodyGeometry::from_shape(p1)),
            ("Original Cylinder (Bagian 2)".to_string(), BodyGeometry::from_shape(p2)),
        ];

        let mut cmd = SplitBodyCommand::new(initial_id, result_bodies);
        cmd.apply(&mut model);

        assert_eq!(model.doc.bodies.len(), 2);
        assert_eq!(model.geometry.len(), 2);

        // Revert (Undo)
        cmd.revert(&mut model);
        assert_eq!(model.doc.bodies.len(), 1);
        assert_eq!(model.geometry.len(), 1);

        // Re-apply (Redo)
        cmd.apply(&mut model);
        assert_eq!(model.doc.bodies.len(), 2);
        assert_eq!(model.geometry.len(), 2);
    }

    #[test]
    fn test_add_multiple_solids_command_undo_redo() {
        let mut model = ModelDoc::default();
        let circle_profile = Profile::Circle { center: (0.0, 0.0), radius: 5.0 };
        let shape1 = ducad_kernel::extrude_profile(&circle_profile, 10.0).unwrap();
        let shape2 = ducad_kernel::extrude_profile(&circle_profile, 20.0).unwrap();

        let items = vec![
            ("Solid 1".to_string(), BodyGeometry::from_shape(shape1)),
            ("Solid 2".to_string(), BodyGeometry::from_shape(shape2)),
        ];

        let mut cmd = AddMultipleSolidsCommand::new("Pattern 3D", items);
        cmd.apply(&mut model);

        assert_eq!(model.doc.bodies.len(), 2);
        assert_eq!(model.geometry.len(), 2);
        assert_eq!(cmd.created_ids().len(), 2);

        // Revert (Undo)
        cmd.revert(&mut model);
        assert_eq!(model.doc.bodies.len(), 0);
        assert_eq!(model.geometry.len(), 0);

        // Re-apply (Redo)
        cmd.apply(&mut model);
        assert_eq!(model.doc.bodies.len(), 2);
        assert_eq!(model.geometry.len(), 2);
    }

}
