//! Check niat desain (PLAN_GERBANG_VERIFIKASI Fase 2): "fitur yang diminta
//! memang ada". Semuanya diukur dari face B-rep (`FaceInfo`) dan uji titik,
//! tanpa oplog, sehingga berlaku sama untuk part DuCAD maupun body hasil
//! impor STEP dari CAD lain.
//!
//! Prinsip: bila sesuatu tidak bisa diukur, hasilnya `Err` (status
//! `error`), tidak pernah `pass`.

use ducad_kernel::{FaceInfo, KernelShape, SurfaceKind};
use glam::DVec3;
use serde_json::json;

use super::dfm::{holes, ConcaveCylinder};
use super::run::Outcome;
use super::types::CheckAxis;
use crate::inspect::round4;
use crate::select::ANG_TOL_DEG;

type R = Result<Outcome, String>;

/// Batas sudut "sejajar" untuk normal face pada `planar_face_at` / fitur bidang.
const PLANE_ANG_TOL_DEG: f64 = 1.0;

fn r4(v: DVec3) -> [f64; 3] {
    v.to_array().map(round4)
}

/// Lubang berdiameter `d ± tol` (opsional sejajar `axis`).
fn matching_holes(
    faces: &[FaceInfo],
    d: f64,
    tol: f64,
    axis: Option<CheckAxis>,
) -> Vec<ConcaveCylinder> {
    let cos_tol = ANG_TOL_DEG.to_radians().cos();
    holes(faces)
        .into_iter()
        .filter(|h| (2.0 * h.radius - d).abs() <= tol)
        .filter(|h| match axis {
            Some(a) => h.dir.dot(DVec3::from_array(a.unit())).abs() >= cos_tol,
            None => true,
        })
        .collect()
}

/// Jarak titik `p` ke garis sumbu lubang.
fn axis_distance(h: &ConcaveCylinder, p: DVec3) -> f64 {
    (p - h.center).cross(h.dir).length()
}

/// Lubang tembus = kedua ujung aksialnya terbuka ke udara di seluruh
/// penampangnya. Uji pada cincin titik di 0,7 × radius, BUKAN di sumbu:
/// lantai counterbore ditembus lubang lebih kecil, sehingga sumbunya masih
/// udara walau counterbore itu sendiri buntu.
pub fn is_through(shape: &KernelShape, h: &ConcaveCylinder) -> bool {
    let eps = (0.02 * h.radius).max(0.05);
    let half = 0.5 * h.depth + eps;
    let (u, w) = plane_basis(h.dir);
    let ring = 0.7 * h.radius;
    let end_open = |c: DVec3| {
        let outside = [u, -u, w, -w]
            .iter()
            .filter(|d| !ducad_kernel::direct::point_inside(shape, c + **d * ring))
            .count();
        outside >= 3
    };
    end_open(h.center + h.dir * half) && end_open(h.center - h.dir * half)
}

fn through_ok(want: Option<bool>, got: bool) -> bool {
    want.is_none_or(|w| w == got)
}

fn through_word(t: bool) -> &'static str {
    if t {
        "tembus"
    } else {
        "buntu"
    }
}

/// `hole_at`.
#[allow(clippy::too_many_arguments)]
pub(super) fn hole_at(
    shape: &KernelShape,
    d: f64,
    at: [f64; 3],
    axis: Option<CheckAxis>,
    tol: f64,
    pos_tol: f64,
    through: Option<bool>,
) -> R {
    let faces = ducad_kernel::enumerate_faces(shape);
    let p = DVec3::from_array(at);
    let cands = matching_holes(&faces, d, tol, axis);
    let expected = json!({ "diameter": d, "at": at, "pos_tol": pos_tol, "tol": tol,
                           "axis": axis, "through": through });
    let best = cands
        .iter()
        .map(|h| (axis_distance(h, p), h))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((dist, h)) = best else {
        return Ok(Outcome::new(
            false,
            json!({ "found": 0 }),
            expected,
            format!("tidak ada lubang Ø{d} ± {tol} di body"),
        )
        .at(Some(at)));
    };
    let thru = is_through(shape, h);
    let near = dist <= pos_tol;
    let pass = near && through_ok(through, thru);
    let msg = if !near {
        format!(
            "lubang Ø{d} terdekat berjarak {:.4} mm dari titik yang diminta (toleransi {pos_tol})",
            dist
        )
    } else if !through_ok(through, thru) {
        format!(
            "lubang Ø{d} ada di posisi yang diminta, tetapi {} (diminta {})",
            through_word(thru),
            through_word(!thru)
        )
    } else {
        format!(
            "lubang Ø{d} ada, sumbu {:.4} mm dari titik yang diminta",
            dist
        )
    };
    Ok(Outcome::new(
        pass,
        json!({ "distance": round4(dist), "diameter": round4(2.0 * h.radius),
                "center": r4(h.center), "axis": r4(h.dir), "depth": round4(h.depth),
                "through": thru }),
        expected,
        msg,
    )
    .at(Some(if near { r4(h.center) } else { at })))
}

/// Basis ortonormal bidang tegak lurus `n`.
fn plane_basis(n: DVec3) -> (DVec3, DVec3) {
    let a = if n.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
    let u = n.cross(a).normalize();
    (u, n.cross(u))
}

/// `hole_pattern`.
#[allow(clippy::too_many_arguments)]
pub(super) fn hole_pattern(
    shape: &KernelShape,
    d: f64,
    count: usize,
    pcd: Option<f64>,
    center: Option<[f64; 3]>,
    spacing: Option<f64>,
    tol: f64,
    pos_tol: f64,
    through: Option<bool>,
) -> R {
    let faces = ducad_kernel::enumerate_faces(shape);
    let hs = matching_holes(&faces, d, tol, None);
    let expected = json!({ "diameter": d, "count": count, "pcd": pcd, "center": center,
                           "spacing": spacing, "pos_tol": pos_tol, "through": through });
    if hs.len() != count {
        return Ok(Outcome::new(
            false,
            json!({ "count": hs.len(), "centers": hs.iter().map(|h| r4(h.center)).collect::<Vec<_>>() }),
            expected,
            format!("{} lubang Ø{d} ± {tol}, pola meminta {count}", hs.len()),
        ));
    }
    if count == 0 {
        return Ok(Outcome::new(
            true,
            json!({ "count": 0 }),
            expected,
            "tidak ada lubang, sesuai".into(),
        ));
    }
    let wrong_through: Vec<[f64; 3]> = hs
        .iter()
        .filter(|h| !through_ok(through, is_through(shape, h)))
        .map(|h| r4(h.center))
        .collect();
    if !wrong_through.is_empty() {
        return Ok(Outcome::new(
            false,
            json!({ "count": count, "wrong_through": wrong_through }),
            expected,
            format!(
                "{} dari {count} lubang tidak {}",
                wrong_through.len(),
                through_word(through.unwrap_or(true))
            ),
        )
        .at(wrong_through.first().copied()));
    }
    let n = hs[0].dir;
    let cos_tol = ANG_TOL_DEG.to_radians().cos();
    if hs.iter().any(|h| h.dir.dot(n).abs() < cos_tol) {
        return Err("sumbu lubang dalam pola tidak sejajar".into());
    }
    // Proyeksi pusat ke bidang tegak lurus sumbu.
    let centroid = hs.iter().map(|h| h.center).sum::<DVec3>() / count as f64;
    let c0 = center.map(DVec3::from_array).unwrap_or(centroid);
    let flat: Vec<DVec3> = hs
        .iter()
        .map(|h| {
            let v = h.center - c0;
            v - n * v.dot(n)
        })
        .collect();
    let mut worst = 0.0_f64;
    let mut worst_at: Option<[f64; 3]> = None;
    let mut note = |err: f64, at: DVec3| {
        if err > worst {
            worst = err;
            worst_at = Some(r4(at));
        }
    };
    if let Some(pcd) = pcd {
        let r = 0.5 * pcd;
        for (v, h) in flat.iter().zip(&hs) {
            note((v.length() - r).abs(), h.center);
        }
        if count >= 2 {
            let (u, w) = plane_basis(n);
            let mut ang: Vec<(f64, DVec3)> = flat
                .iter()
                .zip(&hs)
                .map(|(v, h)| (v.dot(w).atan2(v.dot(u)), h.center))
                .collect();
            ang.sort_by(|a, b| a.0.total_cmp(&b.0));
            let step = std::f64::consts::TAU / count as f64;
            for i in 0..count {
                let next = if i + 1 < count {
                    ang[i + 1].0
                } else {
                    ang[0].0 + std::f64::consts::TAU
                };
                // Galat busur dibagi dua: tiap ujung boleh meleset pos_tol.
                note(0.5 * ((next - ang[i].0) - step).abs() * r, ang[i].1);
            }
        }
    }
    if let Some(s) = spacing {
        if count < 2 {
            return Err("spacing butuh minimal 2 lubang".into());
        }
        for (i, a) in flat.iter().enumerate() {
            let nn = flat
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, b)| (*a - *b).length())
                .fold(f64::MAX, f64::min);
            note(0.5 * (nn - s).abs(), hs[i].center);
        }
    }
    let pass = worst <= pos_tol;
    Ok(Outcome::new(
        pass,
        json!({ "count": count, "max_position_error": round4(worst),
                "center": r4(c0 + n * (centroid - c0).dot(n)),
                "centers": hs.iter().map(|h| r4(h.center)).collect::<Vec<_>>() }),
        expected,
        if pass {
            format!("pola {count} lubang Ø{d} sesuai, galat posisi terbesar {worst:.4} mm")
        } else {
            format!("pola {count} lubang Ø{d} meleset {worst:.4} mm (toleransi {pos_tol})")
        },
    )
    .at(if pass { None } else { worst_at }))
}

/// Fitur geometris yang sudah ditemukan.
#[derive(Debug, Clone, Copy)]
pub enum Feature {
    Axis { p: DVec3, d: DVec3 },
    Plane { p: DVec3, n: DVec3 },
}

/// Fitur yang dicari, dengan angka sudah dievaluasi.
#[derive(Debug, Clone, Copy)]
pub enum FeatureQuery {
    Hole { d: f64, tol: f64, near: [f64; 3] },
    Plane { normal: [f64; 3], near: [f64; 3] },
}

fn unit(v: [f64; 3]) -> Result<DVec3, String> {
    let n = DVec3::from_array(v);
    if !n.is_finite() || n.length() < 1e-9 {
        return Err(format!("vektor normal {v:?} tidak valid"));
    }
    Ok(n.normalize())
}

/// Jarak titik ke kotak pembatas face (0 bila di dalam).
fn bbox_distance(b: &([f64; 3], [f64; 3]), p: DVec3) -> f64 {
    let lo = DVec3::from_array(b.0);
    let hi = DVec3::from_array(b.1);
    (p.clamp(lo, hi) - p).length()
}

fn planar_with_normal(faces: &[FaceInfo], n: DVec3) -> impl Iterator<Item = &FaceInfo> {
    let cos_tol = PLANE_ANG_TOL_DEG.to_radians().cos();
    faces.iter().filter(move |f| {
        matches!(f.kind, SurfaceKind::Plane) && DVec3::from_array(f.normal).dot(n) >= cos_tol
    })
}

/// Temukan fitur `q` pada face body.
pub fn find_feature(faces: &[FaceInfo], q: FeatureQuery) -> Result<Feature, String> {
    match q {
        FeatureQuery::Hole { d, tol, near } => {
            let p = DVec3::from_array(near);
            holes(faces)
                .into_iter()
                .filter(|h| (2.0 * h.radius - d).abs() <= tol)
                .min_by(|a, b| axis_distance(a, p).total_cmp(&axis_distance(b, p)))
                .map(|h| Feature::Axis {
                    p: h.center,
                    d: h.dir,
                })
                .ok_or_else(|| format!("tidak ada lubang Ø{d} ± {tol} untuk fitur jarak"))
        }
        FeatureQuery::Plane { normal, near } => {
            let n = unit(normal)?;
            let p = DVec3::from_array(near);
            planar_with_normal(faces, n)
                .min_by(|a, b| bbox_distance(&a.bbox, p).total_cmp(&bbox_distance(&b.bbox, p)))
                .map(|f| Feature::Plane {
                    p: DVec3::from_array(f.centroid),
                    n,
                })
                .ok_or_else(|| format!("tidak ada face datar dengan normal {normal:?}"))
        }
    }
}

/// Jarak dua fitur sejajar.
pub fn feature_distance(a: Feature, b: Feature) -> Result<f64, String> {
    let cos_tol = ANG_TOL_DEG.to_radians().cos();
    let sin_tol = ANG_TOL_DEG.to_radians().sin();
    match (a, b) {
        (Feature::Axis { p: p1, d: d1 }, Feature::Axis { p: p2, d: d2 }) => {
            if d1.dot(d2).abs() < cos_tol {
                return Err("dua sumbu lubang tidak sejajar".into());
            }
            Ok((p2 - p1).cross(d1).length())
        }
        (Feature::Plane { p: p1, n: n1 }, Feature::Plane { p: p2, n: n2 }) => {
            if n1.dot(n2).abs() < cos_tol {
                return Err("dua bidang tidak sejajar".into());
            }
            Ok((p2 - p1).dot(n1).abs())
        }
        (Feature::Axis { p: pa, d }, Feature::Plane { p: pp, n })
        | (Feature::Plane { p: pp, n }, Feature::Axis { p: pa, d }) => {
            if d.dot(n).abs() > sin_tol {
                return Err("sumbu lubang tidak sejajar dengan bidang".into());
            }
            Ok((pa - pp).dot(n).abs())
        }
    }
}

/// `feature_distance`.
pub(super) fn feature_distance_check(
    shape: &KernelShape,
    a: FeatureQuery,
    b: FeatureQuery,
    expect: f64,
    tol: f64,
) -> R {
    let faces = ducad_kernel::enumerate_faces(shape);
    let fa = find_feature(&faces, a)?;
    let fb = find_feature(&faces, b)?;
    let dist = feature_distance(fa, fb)?;
    let pass = (dist - expect).abs() <= tol;
    Ok(Outcome::new(
        pass,
        json!(round4(dist)),
        json!({ "expect": expect, "tol": tol }),
        format!("jarak fitur {dist:.4} mm, diharapkan {expect} ± {tol}"),
    ))
}

/// `planar_face_at`.
pub(super) fn planar_face_at(
    shape: &KernelShape,
    normal: [f64; 3],
    through: [f64; 3],
    min_area: Option<f64>,
    tol: f64,
) -> R {
    let n = unit(normal)?;
    let p = DVec3::from_array(through);
    let faces = ducad_kernel::enumerate_faces(shape);
    let expected =
        json!({ "normal": normal, "through": through, "min_area": min_area, "tol": tol });
    // Kandidat terdekat: selisih bidang + jarak ke luasan face.
    let scored: Vec<(f64, f64, &FaceInfo)> = planar_with_normal(&faces, n)
        .map(|f| {
            let off = (p - DVec3::from_array(f.centroid)).dot(n).abs();
            (off, bbox_distance(&f.bbox, p), f)
        })
        .collect();
    let hit = scored
        .iter()
        .find(|(off, out, f)| *off <= tol && *out <= tol && min_area.is_none_or(|m| f.area >= m));
    if let Some((off, _, f)) = hit {
        return Ok(Outcome::new(
            true,
            json!({ "offset": round4(*off), "area": round4(f.area), "centroid": f.centroid.map(round4) }),
            expected,
            format!(
                "face datar ada, bidangnya {off:.4} mm dari titik, luas {:.2} mm²",
                f.area
            ),
        ));
    }
    let nearest = scored
        .iter()
        .min_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
    let (measured, msg) = match nearest {
        Some((off, out, f)) => (
            json!({ "offset": round4(*off), "outside": round4(*out), "area": round4(f.area) }),
            format!(
                "tidak ada face datar normal {normal:?} melewati titik; terdekat bergeser {off:.4} mm, di luar luasan {out:.4} mm, luas {:.2} mm²",
                f.area
            ),
        ),
        None => (
            json!({ "found": 0 }),
            format!("tidak ada face datar dengan normal {normal:?}"),
        ),
    };
    Ok(Outcome::new(false, measured, expected, msg).at(Some(through)))
}

/// `symmetry`.
pub(super) fn symmetry(shape: &KernelShape, axis: CheckAxis, offset: f64, tol_pct: f64) -> R {
    let n = DVec3::from_array(axis.unit());
    let v = shape.volume().abs();
    if v <= 1e-9 {
        return Err("body tidak bervolume".into());
    }
    let mirrored = ducad_kernel::advanced::mirror_shape(shape, n * offset, n)
        .map_err(|e| format!("cermin gagal: {e:#}"))?;
    let common = match ducad_kernel::intersect(shape, &mirrored) {
        Ok(s) => s.volume().abs(),
        Err(e) if e.to_string().to_lowercase().contains("empty") => 0.0,
        Err(e) => return Err(format!("irisan gagal: {e:#}")),
    };
    let pct = 100.0 * 2.0 * (v - common).max(0.0) / v;
    let pass = pct <= tol_pct;
    Ok(Outcome::new(
        pass,
        json!({ "asymmetric_pct": round4(pct) }),
        json!({ "axis": axis, "offset": offset, "tol_pct": tol_pct }),
        format!("{pct:.4}% volume berbeda dari bayangan cerminnya (batas {tol_pct}%)"),
    ))
}
