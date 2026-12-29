//! Render SVG/PNG deterministik untuk umpan balik visual agent (P2.3).

use ducad_kernel::{HlrLineKind, SnapshotBody, SnapshotCamera, SnapshotOptions, VectorSnapshot};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{OpError, OpErrorCode, OpResult};
use crate::session::Session;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Iso,
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

impl View {
    /// (arah `eye − target` belum dinormalisasi, `up`).
    pub fn direction_up(self) -> (Vec3, Vec3) {
        match self {
            View::Iso => (Vec3::new(1.0, -1.0, 1.0), Vec3::Z),
            View::Front => (Vec3::new(0.0, -1.0, 0.0), Vec3::Z),
            View::Back => (Vec3::new(0.0, 1.0, 0.0), Vec3::Z),
            View::Right => (Vec3::new(1.0, 0.0, 0.0), Vec3::Z),
            View::Left => (Vec3::new(-1.0, 0.0, 0.0), Vec3::Z),
            View::Top => (Vec3::new(0.0, 0.0, 1.0), Vec3::Y),
            View::Bottom => (Vec3::new(0.0, 0.0, -1.0), Vec3::Y),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub view: View,
    pub width: u32,
    pub height: u32,
    pub hidden_lines: bool,
    /// `None` = semua body terlihat.
    pub bodies: Option<Vec<String>>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            view: View::Iso,
            width: 800,
            height: 600,
            hidden_lines: false,
            bodies: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderResult {
    pub svg: String,
    pub visible_segments: usize,
    pub hidden_segments: usize,
}

const FOV_Y_DEG: f32 = 45.0;
const MAX_SVG_BYTES: usize = 300 * 1024;

/// Kamera ortografik deterministik yang membingkai bbox `lo..hi`.
fn camera_for_bbox(lo: Vec3, hi: Vec3, view: View, width: u32, height: u32) -> SnapshotCamera {
    let c = (lo + hi) * 0.5;
    let diag = (hi - lo).length().max(1.0);
    let fov = FOV_Y_DEG.to_radians();
    let dist = 0.6 * diag / (fov * 0.5).tan();
    let (dir, up) = view.direction_up();
    SnapshotCamera {
        eye: c + dir.normalize() * dist,
        target: c,
        up,
        fov_y: fov,
        width_px: width as f32,
        height_px: height as f32,
        near: 0.1,
        orthographic: true,
    }
}

/// Warna lapisan volume yang bertambah pada render diff.
pub const DIFF_ADDED_COLOR: &str = "#16a34a";
/// Warna lapisan volume yang hilang pada render diff.
pub const DIFF_REMOVED_COLOR: &str = "#dc2626";

/// Render diff berwarna (P8.3): lapisan 1 = body versi baru `b` (warna
/// default), lapisan 2 = volume bertambah (hijau), lapisan 3 = volume hilang
/// (merah, putus-putus). Oklusi antar-lapisan diabaikan; tanpa garis
/// tersembunyi.
pub fn render_diff_svg(
    b: &Session,
    shapes: &crate::diff::DiffShapes,
    view: View,
    width: u32,
    height: u32,
) -> OpResult<RenderResult> {
    use crate::model::BodyGeometry;
    let model = b.model();
    let base: Vec<&BodyGeometry> = model
        .doc
        .bodies
        .iter()
        .filter(|(_, body)| body.visible)
        .filter_map(|(id, _)| model.geometry.get(id))
        .collect();
    let clone_geo = |s: &ducad_kernel::KernelShape| -> OpResult<BodyGeometry> {
        let c = ducad_kernel::clone_shape(s).map_err(|e| OpError::kernel("Render diff", e))?;
        Ok(BodyGeometry::from_shape(c))
    };
    let added = shapes
        .added
        .iter()
        .map(clone_geo)
        .collect::<OpResult<Vec<_>>>()?;
    let removed = shapes
        .removed
        .iter()
        .map(clone_geo)
        .collect::<OpResult<Vec<_>>>()?;
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for g in base
        .iter()
        .copied()
        .chain(added.iter())
        .chain(removed.iter())
    {
        if let Some((a, z)) = g.mesh.bounding_box() {
            lo = lo.min(Vec3::from_array(a));
            hi = hi.max(Vec3::from_array(z));
        }
    }
    if lo.x > hi.x {
        return Err(OpError::invalid("tidak ada body untuk dirender"));
    }
    let camera = camera_for_bbox(lo, hi, view, width, height);
    let options = SnapshotOptions {
        include_hidden: false,
        ..SnapshotOptions::default()
    };
    let snap = |geos: &[&BodyGeometry]| {
        let bodies: Vec<SnapshotBody> = geos
            .iter()
            .map(|g| SnapshotBody::new(&g.edge_lines, &g.mesh))
            .collect();
        ducad_kernel::extract_vector_snapshot(&camera, &bodies, &[], &options)
    };
    let s_base = snap(&base);
    let s_added = snap(&added.iter().collect::<Vec<_>>());
    let s_removed = snap(&removed.iter().collect::<Vec<_>>());
    let o_base = ducad_io::svg::SvgSnapshotOptions {
        background: Some("#ffffff".into()),
        include_hidden: false,
        ..Default::default()
    };
    let colored = |color: &str, dash: Option<&str>| ducad_io::svg::SvgSnapshotOptions {
        visible_color: color.into(),
        silhouette_color: color.into(),
        visible_stroke_px: 2.0,
        silhouette_stroke_px: 1.6,
        include_hidden: false,
        visible_dasharray: dash.map(str::to_string),
        ..Default::default()
    };
    let (o_added, o_removed) = (
        colored(DIFF_ADDED_COLOR, None),
        colored(DIFF_REMOVED_COLOR, Some("5 3")),
    );
    let svg = ducad_io::svg::export_vector_snapshot_svg_layers(&[
        (&s_base, &o_base),
        (&s_added, &o_added),
        (&s_removed, &o_removed),
    ])
    .map_err(|e| OpError::new(OpErrorCode::Io, format!("gagal membuat SVG diff: {e:#}")))?;
    let svg = match svg.find("<svg") {
        Some(i) => svg[i..].to_string(),
        None => svg,
    };
    let count = |s: &ducad_kernel::VectorSnapshot| s.segments.len();
    Ok(RenderResult {
        svg,
        visible_segments: count(&s_base) + count(&s_added) + count(&s_removed),
        hidden_segments: 0,
    })
}

/// Render body sesi sebagai SVG garis (tampak + opsional tersembunyi).
pub fn render_svg(s: &Session, opt: &RenderOptions) -> OpResult<RenderResult> {
    let model = s.model();
    let picked = pick_bodies(opt, |n| s.body(n), model)?;
    render_picked(&picked, opt)
}

/// Seperti [`render_svg`] tetapi di atas state pinjaman — dipakai jembatan
/// live (P5).
pub fn render_svg_core(
    core: &crate::session::SessionCore,
    opt: &RenderOptions,
) -> OpResult<RenderResult> {
    let picked = pick_bodies(opt, |n| core.body(n), core.model)?;
    render_picked(&picked, opt)
}

fn color_to_hex(c: [f32; 4]) -> String {
    let r = (c[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn body_custom_color(mat: &ducad_core::Material) -> Option<String> {
    let def = ducad_core::Material::default();
    if (mat.base_color[0] - def.base_color[0]).abs() < 1e-3
        && (mat.base_color[1] - def.base_color[1]).abs() < 1e-3
        && (mat.base_color[2] - def.base_color[2]).abs() < 1e-3
    {
        None
    } else {
        Some(color_to_hex(mat.base_color))
    }
}

/// Body yang akan dirender: daftar `opt.bodies`, atau semua body terlihat.
fn pick_bodies<'m>(
    opt: &RenderOptions,
    lookup: impl Fn(&str) -> OpResult<(ducad_core::BodyId, &'m crate::model::BodyGeometry)>,
    model: &'m crate::model::ModelDoc,
) -> OpResult<Vec<(&'m ducad_core::Body, &'m crate::model::BodyGeometry)>> {
    let mut picked = Vec::new();
    match &opt.bodies {
        Some(names) => {
            for n in names {
                let (id, geo) = lookup(n)?;
                let b = model.doc.bodies.get(id).ok_or_else(|| {
                    OpError::new(OpErrorCode::UnknownRef, format!("Body {n} tidak ditemukan"))
                })?;
                picked.push((b, geo));
            }
        }
        None => {
            for (id, b) in model.doc.bodies.iter() {
                if let (true, Some(geo)) = (b.visible, model.geometry.get(id)) {
                    picked.push((b, geo));
                }
            }
        }
    }
    Ok(picked)
}

fn render_picked(
    picked: &[(&ducad_core::Body, &crate::model::BodyGeometry)],
    opt: &RenderOptions,
) -> OpResult<RenderResult> {
    if opt.width == 0 || opt.height == 0 || opt.width > 8192 || opt.height > 8192 {
        return Err(OpError::invalid(format!(
            "ukuran render harus 1..=8192 piksel (diberikan {}x{})",
            opt.width, opt.height
        )));
    }
    if picked.is_empty() {
        return Err(OpError::invalid("tidak ada body untuk dirender"));
    }

    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for (_, g) in picked {
        if let Some((a, b)) = g.mesh.bounding_box() {
            lo = lo.min(Vec3::from_array(a));
            hi = hi.max(Vec3::from_array(b));
        }
    }
    if lo.x > hi.x {
        return Err(OpError::new(
            OpErrorCode::EmptyResult,
            "body yang dipilih tidak punya mesh",
        ));
    }
    let camera = camera_for_bbox(lo, hi, opt.view, opt.width, opt.height);

    let has_any_custom_color = picked
        .iter()
        .any(|(b, _)| body_custom_color(&b.material).is_some());
    let single_color = if picked.len() == 1 {
        body_custom_color(&picked[0].0.material)
    } else {
        let first_color = body_custom_color(&picked[0].0.material);
        if picked
            .iter()
            .all(|(b, _)| body_custom_color(&b.material) == first_color)
        {
            first_color
        } else {
            None
        }
    };

    let mut min_segment_px = SnapshotOptions::default().min_segment_px;
    let mut attempt = 0;
    loop {
        let options = SnapshotOptions {
            include_hidden: opt.hidden_lines,
            min_segment_px,
            ..SnapshotOptions::default()
        };

        let (svg, visible_segments, hidden_segments) = if !has_any_custom_color
            || single_color.is_some()
        {
            let snap_bodies: Vec<SnapshotBody> = picked
                .iter()
                .map(|(_, g)| SnapshotBody::new(&g.edge_lines, &g.mesh))
                .collect();
            let snap = ducad_kernel::extract_vector_snapshot(&camera, &snap_bodies, &[], &options);
            let color = single_color.clone().unwrap_or_else(|| "#111827".to_string());
            let silhouette_color = if single_color.is_some() {
                color.clone()
            } else {
                "#374151".to_string()
            };
            let svg_opts = ducad_io::svg::SvgSnapshotOptions {
                background: Some("#ffffff".into()),
                include_hidden: opt.hidden_lines,
                visible_color: color,
                silhouette_color,
                ..Default::default()
            };
            let svg = ducad_io::svg::export_vector_snapshot_svg_string(&snap, &svg_opts)
                .map_err(|e| OpError::new(OpErrorCode::Io, format!("gagal membuat SVG: {e:#}")))?;
            let hidden = snap.count(HlrLineKind::Hidden);
            (svg, snap.segments.len() - hidden, hidden)
        } else {
            let mut layers = Vec::new();
            let mut total_visible = 0;
            let mut total_hidden = 0;
            for (i, (b, g)) in picked.iter().enumerate() {
                let body_snaps: Vec<SnapshotBody> = picked
                    .iter()
                    .enumerate()
                    .map(|(j, (_, other_g))| {
                        if j == i {
                            SnapshotBody::new(&g.edge_lines, &g.mesh)
                        } else {
                            SnapshotBody::new(&[], &other_g.mesh)
                        }
                    })
                    .collect();
                let snap =
                    ducad_kernel::extract_vector_snapshot(&camera, &body_snaps, &[], &options);
                let hex = body_custom_color(&b.material).unwrap_or_else(|| "#111827".to_string());
                let opts = ducad_io::svg::SvgSnapshotOptions {
                    background: if i == 0 {
                        Some("#ffffff".into())
                    } else {
                        None
                    },
                    include_hidden: opt.hidden_lines,
                    visible_color: hex.clone(),
                    silhouette_color: hex,
                    ..Default::default()
                };
                let h = snap.count(HlrLineKind::Hidden);
                total_visible += snap.segments.len() - h;
                total_hidden += h;
                layers.push((snap, opts));
            }
            let layer_refs: Vec<(&VectorSnapshot, &ducad_io::svg::SvgSnapshotOptions)> = layers
                .iter()
                .map(|(s, o)| (s, o))
                .collect();
            let svg = ducad_io::svg::export_vector_snapshot_svg_layers(&layer_refs)
                .map_err(|e| OpError::new(OpErrorCode::Io, format!("gagal membuat SVG: {e:#}")))?;
            (svg, total_visible, total_hidden)
        };

        attempt += 1;
        if svg.len() > MAX_SVG_BYTES && attempt <= 3 {
            min_segment_px *= 2.0;
            continue;
        }

        // Prolog XML dibuang: opsional di SVG, dan hasilnya jadi diawali `<svg`.
        let svg = match svg.find("<svg") {
            Some(i) => svg[i..].to_string(),
            None => svg,
        };
        return Ok(RenderResult {
            svg,
            visible_segments,
            hidden_segments,
        });
    }
}

/// Gaya gambar `render_view`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RenderStyle {
    /// Garis tepi vektor (HLR) — cepat, deterministik, untuk verifikasi bentuk.
    #[default]
    Lines,
    /// Foto-realistis (path tracing): material, bayangan, dan pantulan nyata.
    Photo,
}

/// Jumlah sampel bawaan render foto (cukup bersih setelah denoise).
pub const PHOTO_DEFAULT_SAMPLES: u32 = 96;
/// Batas sampel render foto lewat tool (menjaga waktu respons agent).
pub const PHOTO_MAX_SAMPLES: u32 = 4096;

/// Permintaan render foto-realistis.
///
/// Engine SENGAJA tidak merender sendiri: path tracer membutuhkan wgpu, dan
/// `ducad-engine` tidak boleh bergantung padanya (lihat tes
/// `engine_has_no_gui_dependency`). Binari yang mampu (CLI, server MCP,
/// aplikasi) mendaftarkan pelaksananya lewat [`install_photo_renderer`] —
/// lihat `ducad_photoreal::install`.
pub struct PhotoRequest<'a> {
    pub bodies: Vec<(&'a ducad_core::Body, &'a crate::model::BodyGeometry)>,
    pub view: View,
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    /// Kunci lingkungan studio (mis. `studio_soft`); `None` = bawaan.
    pub environment: Option<String>,
}

/// Hasil render foto.
#[derive(Debug, Clone)]
pub struct PhotoOutput {
    pub png: Vec<u8>,
    /// Jalur hitung yang dipakai: `"gpu"` atau `"cpu"`.
    pub backend: &'static str,
    pub samples: u32,
}

/// Pelaksana render foto yang didaftarkan binari.
pub type PhotoRenderer = fn(&PhotoRequest<'_>) -> OpResult<PhotoOutput>;

static PHOTO_RENDERER: std::sync::OnceLock<PhotoRenderer> = std::sync::OnceLock::new();

/// Daftarkan pelaksana render foto. Panggilan kedua diabaikan (pelaksana
/// pertama tetap dipakai).
pub fn install_photo_renderer(renderer: PhotoRenderer) {
    let _ = PHOTO_RENDERER.set(renderer);
}

/// Apakah build ini bisa merender foto.
pub fn photo_renderer_available() -> bool {
    PHOTO_RENDERER.get().is_some()
}

fn render_photo_picked(
    picked: Vec<(&ducad_core::Body, &crate::model::BodyGeometry)>,
    opt: &RenderOptions,
    samples: Option<u32>,
    environment: Option<String>,
) -> OpResult<PhotoOutput> {
    let Some(renderer) = PHOTO_RENDERER.get() else {
        return Err(OpError::new(
            OpErrorCode::Unsupported,
            "photo rendering is not available in this build",
        )
        .with_hint("use style \"lines\" (the default) instead"));
    };
    if opt.width == 0 || opt.height == 0 || opt.width > 4096 || opt.height > 4096 {
        return Err(OpError::invalid(format!(
            "ukuran render foto harus 1..=4096 piksel (diberikan {}x{})",
            opt.width, opt.height
        )));
    }
    if picked.is_empty() {
        return Err(OpError::invalid("tidak ada body untuk dirender"));
    }
    renderer(&PhotoRequest {
        bodies: picked,
        view: opt.view,
        width: opt.width,
        height: opt.height,
        samples: samples
            .unwrap_or(PHOTO_DEFAULT_SAMPLES)
            .clamp(1, PHOTO_MAX_SAMPLES),
        environment,
    })
}

/// Render foto-realistis body sesi (`opt.hidden_lines` tidak berlaku).
pub fn render_photo(
    s: &Session,
    opt: &RenderOptions,
    samples: Option<u32>,
    environment: Option<String>,
) -> OpResult<PhotoOutput> {
    let picked = pick_bodies(opt, |n| s.body(n), s.model())?;
    render_photo_picked(picked, opt, samples, environment)
}

/// Seperti [`render_photo`] tetapi di atas state pinjaman (jembatan live).
pub fn render_photo_core(
    core: &crate::session::SessionCore,
    opt: &RenderOptions,
    samples: Option<u32>,
    environment: Option<String>,
) -> OpResult<PhotoOutput> {
    let picked = pick_bodies(opt, |n| core.body(n), core.model)?;
    render_photo_picked(picked, opt, samples, environment)
}

/// Rasterisasi SVG ke PNG berlatar putih.
#[cfg(feature = "raster")]
pub fn svg_to_png(svg: &str, width: u32, height: u32) -> OpResult<Vec<u8>> {
    use resvg::tiny_skia::{Color, Pixmap, Transform};
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default())
        .map_err(|e| OpError::new(OpErrorCode::Io, format!("SVG tidak valid: {e}")))?;
    let mut pixmap = Pixmap::new(width, height)
        .ok_or_else(|| OpError::invalid(format!("ukuran PNG tidak valid {width}x{height}")))?;
    pixmap.fill(Color::WHITE);
    let size = tree.size();
    let transform =
        Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap
        .encode_png()
        .map_err(|e| OpError::new(OpErrorCode::Io, format!("gagal encode PNG: {e}")))
}
