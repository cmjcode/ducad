#!/usr/bin/env python3
"""Korpus "kegagalan diam-diam" untuk gerbang verifikasi DuCAD.

Membuat part prismatik dengan CadQuery (OpenCascade), yaitu generator yang
juga dipakai agen AI, lalu menulis tiga jenis varian per part:

- ``ok``: sesuai niat. Harus LULUS.
- ``benign``: berubah di hal yang tidak diminta spec (chamfer tepi luar).
  Harus LULUS; mengukur lulus palsu sebaliknya (penolakan palsu).
- mutasi lain: salah secara halus seperti yang dibuat agen (lubang hilang,
  bergeser 1 mm, diameter salah, buntu, dinding tipis). Harus GAGAL.

Spec ditulis dari parameter niat, BUKAN diukur dari geometri, sehingga
pengujian tidak mengukur dirinya sendiri.

Pemakaian (Python 3.10-3.12 dengan cadquery terpasang):

    python generate.py OUT_DIR            # korpus penuh
    python generate.py OUT_DIR --small    # subset kecil untuk tes CI

Keluaran: ``OUT_DIR/<case>.step``, ``OUT_DIR/<family>-<n>.verify.json``,
``OUT_DIR/manifest.json`` berisi {file, spec, expect, family, mutation}.
"""

import json
import math
import sys
from pathlib import Path

import cadquery as cq


def cyl(d, length, base, direction):
    """Silinder pemotong berdiameter d dari titik base ke arah direction."""
    return cq.Workplane().add(
        cq.Solid.makeCylinder(d / 2.0, length, cq.Vector(*base), cq.Vector(*direction))
    )


def spec_doc(process, requirements, checks, rule_packs=None):
    doc = {"schema": "ducad.verify/1", "units": "mm", "process": process,
           "requirements": requirements, "checks": checks}
    if rule_packs:
        doc["rule_packs"] = rule_packs
    return doc


# ---------------------------------------------------------------------------
# A. Pelat dudukan: L x W x T, 4 lubang tembus d pada inset e.
# ---------------------------------------------------------------------------

def plate_family(p):
    L, W, T, d, e = p["L"], p["W"], p["T"], p["d"], p["e"]
    corners = [(e, e), (L - e, e), (e, W - e), (L - e, W - e)]

    def make(holes=corners, dia=d, depth=None, t=T, length=L, chamfer=False):
        body = cq.Workplane().box(length, W, t, centered=False)
        if chamfer:
            body = body.edges(">Z").chamfer(0.5)
        for (x, y) in holes:
            if depth is None:
                body = body.cut(cyl(dia, t + 2, (x, y, -1), (0, 0, 1)))
            else:
                body = body.cut(cyl(dia, depth + 1, (x, y, t - depth), (0, 0, 1)))
        return body

    variants = {
        "ok": make(),
        "benign": make(chamfer=True),
        "drop_hole": make(holes=corners[:3]),
        "move_hole_1mm": make(holes=[(e + 1.0, e)] + corners[1:]),
        "wrong_diameter": make(dia=d - 0.6),
        "blind_hole": make(depth=T / 2.0),
        "thin_plate": make(t=T - 1.0),
        "long_plate": make(length=L + 1.0),
    }
    spacing = min(L - 2 * e, W - 2 * e)
    checks = [
        {"id": "size", "requirement": "R1", "check": "bbox_size", "body": "*",
         "expect": [L, W, T], "tol": 0.05},
        {"id": "holes", "requirement": "R2", "check": "hole_pattern", "body": "*",
         "diameter": d, "count": 4, "spacing": spacing, "through": True},
    ]
    for i, (x, y) in enumerate(corners):
        checks.append({"id": f"hole-{i + 1}", "requirement": "R2", "check": "hole_at",
                       "body": "*", "diameter": d, "at": [x, y, T / 2.0], "axis": "z",
                       "through": True})
    spec = spec_doc("cnc", [
        {"id": "R1", "text": f"plate {L} x {W} x {T} mm"},
        {"id": "R2", "text": f"4 through holes {d} mm at {e} mm from the edges"},
    ], checks)
    return variants, spec


# ---------------------------------------------------------------------------
# B. Flens: piringan OD x T, lubang tengah B, N lubang d pada PCD.
# ---------------------------------------------------------------------------

def flange_family(p):
    OD, T, B, N, d, PCD = p["OD"], p["T"], p["B"], p["N"], p["d"], p["PCD"]

    def pcd_points(n=N, pcd=PCD, skip=None, rotate_one=0.0):
        pts = []
        for i in range(n):
            if skip is not None and i == skip:
                continue
            a = 2 * math.pi * i / n + (math.radians(rotate_one) if i == 0 else 0.0)
            pts.append((pcd / 2 * math.cos(a), pcd / 2 * math.sin(a)))
        return pts

    def make(pts=None, bore=B, bore_depth=None, chamfer=False):
        pts = pcd_points() if pts is None else pts
        body = cq.Workplane().circle(OD / 2).extrude(T)
        if chamfer:
            body = body.faces(">Z").edges().chamfer(0.5)
        if bore_depth is None:
            body = body.cut(cyl(bore, T + 2, (0, 0, -1), (0, 0, 1)))
        else:
            body = body.cut(cyl(bore, bore_depth + 1, (0, 0, T - bore_depth), (0, 0, 1)))
        for (x, y) in pts:
            body = body.cut(cyl(d, T + 2, (x, y, -1), (0, 0, 1)))
        return body

    variants = {
        "ok": make(),
        "benign": make(chamfer=True),
        "drop_pcd_hole": make(pts=pcd_points(skip=1)),
        "rotate_one_hole_3deg": make(pts=pcd_points(rotate_one=3.0)),
        "pcd_plus_1mm": make(pts=pcd_points(pcd=PCD + 1.0)),
        "blind_bore": make(bore_depth=T / 2.0),
        "bore_undersize": make(bore=B - 0.5),
    }
    checks = [
        {"id": "bore", "requirement": "R1", "check": "hole_at", "body": "*",
         "diameter": B, "at": [0, 0, T / 2.0], "axis": "z", "through": True},
        {"id": "bolt-circle", "requirement": "R2", "check": "hole_pattern", "body": "*",
         "diameter": d, "count": N, "pcd": PCD, "center": [0, 0, 0], "through": True},
        {"id": "size", "requirement": "R3", "check": "bbox_size", "body": "*",
         "expect": [OD, OD, T], "tol": 0.05},
    ]
    spec = spec_doc("cnc", [
        {"id": "R1", "text": f"center bore {B} mm through"},
        {"id": "R2", "text": f"{N} x {d} mm holes on PCD {PCD} mm, evenly spaced"},
        {"id": "R3", "text": f"disk {OD} mm x {T} mm"},
    ], checks)
    return variants, spec


# ---------------------------------------------------------------------------
# C. Braket L: alas L x W x T + tegak tebal Tu setinggi H, fillet dalam r.
# ---------------------------------------------------------------------------

def bracket_family(p):
    L, W, T, H, Tu, r, d = p["L"], p["W"], p["T"], p["H"], p["Tu"], p["r"], p["d"]
    base_holes = [(L * 0.65, W * 0.3), (L * 0.65, W * 0.7)]
    up_holes = [(W * 0.3, H * 0.65), (W * 0.7, H * 0.65)]  # (y, z) pada tegak

    def make(height=H, up_t=Tu, fillet=True, base_holes_=base_holes, chamfer=False):
        base = cq.Workplane().box(L, W, T, centered=False)
        up = cq.Workplane().box(up_t, W, height, centered=False)
        body = base.union(up)
        if fillet:
            body = body.edges("|Y").edges(
                cq.selectors.NearestToPointSelector((up_t, W / 2, T))).fillet(r)
        if chamfer:
            body = body.edges("|Y").edges(
                cq.selectors.NearestToPointSelector((L, W / 2, T))).chamfer(0.5)
        for (x, y) in base_holes_:
            body = body.cut(cyl(d, T + 2, (x, y, -1), (0, 0, 1)))
        for (y, z) in up_holes:
            body = body.cut(cyl(d, up_t + 2, (-1, y, z), (1, 0, 0)))
        return body

    variants = {
        "ok": make(),
        "benign": make(chamfer=True),
        "short_upright": make(height=H - 1.0),
        "no_inner_fillet": make(fillet=False),
        "thin_upright": make(up_t=0.6),
        "base_hole_shifted": make(base_holes_=[(L * 0.65 + 1.0, W * 0.3), base_holes[1]]),
    }
    checks = [
        {"id": "size", "requirement": "R1", "check": "bbox_size", "body": "*",
         "expect": [L, W, H], "tol": 0.05},
        {"id": "base-top", "requirement": "R1", "check": "planar_face_at", "body": "*",
         "normal": [0, 0, 1], "through": [L * 0.85, W / 2, T], "min_area": 10},
        {"id": "upright-wall", "requirement": "R4", "check": "min_wall", "body": "*",
         "min": round(Tu * 0.8, 3)},
        {"id": "inner-fillet", "requirement": "R3", "check": "min_internal_radius",
         "body": "*", "axis": "y", "min": round(r * 0.9, 3)},
        {"id": "base-hole-spacing", "requirement": "R2", "check": "feature_distance",
         "body": "*",
         "a": {"hole": {"diameter": d, "near": [base_holes[0][0], base_holes[0][1], 0]}},
         "b": {"plane": {"normal": [-1, 0, 0], "near": [0, W / 2, T / 2]}},
         "expect": base_holes[0][0], "tol": 0.05},
    ]
    for i, (x, y) in enumerate(base_holes):
        checks.append({"id": f"base-hole-{i + 1}", "requirement": "R2", "check": "hole_at",
                       "body": "*", "diameter": d, "at": [x, y, T / 2.0], "axis": "z",
                       "through": True})
    for i, (y, z) in enumerate(up_holes):
        checks.append({"id": f"upright-hole-{i + 1}", "requirement": "R2", "check": "hole_at",
                       "body": "*", "diameter": d, "at": [Tu / 2.0, y, z], "axis": "x",
                       "through": True})
    spec = spec_doc("cnc", [
        {"id": "R1", "text": f"L bracket {L} x {W} mm, {H} mm tall, base {T} mm thick"},
        {"id": "R2", "text": f"2 + 2 through holes {d} mm"},
        {"id": "R3", "text": f"inner corner fillet {r} mm"},
        {"id": "R4", "text": f"upright wall {Tu} mm"},
    ], checks)
    return variants, spec


# ---------------------------------------------------------------------------
# D. Wadah: kotak L x W x H, dibuka atas, dinding t.
# ---------------------------------------------------------------------------

def enclosure_family(p):
    L, W, H, t = p["L"], p["W"], p["H"], p["t"]

    def make(wall=t, height=H):
        return cq.Workplane().box(L, W, height, centered=False).faces(">Z").shell(-wall)

    variants = {
        "ok": make(),
        "thin_wall": make(wall=0.6),
        "short_box": make(height=H - 1.0),
    }
    checks = [
        {"id": "size", "requirement": "R1", "check": "bbox_size", "body": "*",
         "expect": [L, W, H], "tol": 0.05},
        {"id": "wall", "requirement": "R2", "check": "min_wall", "body": "*",
         "min": round(t * 0.9, 3)},
        {"id": "floor", "requirement": "R2", "check": "planar_face_at", "body": "*",
         "normal": [0, 0, 1], "through": [L / 2, W / 2, t], "min_area": 10},
    ]
    spec = spec_doc("fdm", [
        {"id": "R1", "text": f"enclosure {L} x {W} x {H} mm, open top"},
        {"id": "R2", "text": f"walls and floor {t} mm"},
    ], checks)
    return variants, spec


# ---------------------------------------------------------------------------
# E. Blok dengan lubang counterbore untuk baut tanam.
# ---------------------------------------------------------------------------

def cbore_family(p):
    L, W, T, d, cd, cdepth = p["L"], p["W"], p["T"], p["d"], p["cd"], p["cdepth"]
    pts = [(L * 0.25, W / 2), (L * 0.75, W / 2)]

    def make(with_cbore=True, chamfer=False):
        body = cq.Workplane().box(L, W, T, centered=False)
        if chamfer:
            body = body.edges("|Z").chamfer(0.5)
        for (x, y) in pts:
            body = body.cut(cyl(d, T + 2, (x, y, -1), (0, 0, 1)))
            if with_cbore:
                body = body.cut(cyl(cd, cdepth + 1, (x, y, T - cdepth), (0, 0, 1)))
        return body

    variants = {
        "ok": make(),
        "benign": make(chamfer=True),
        "missing_counterbore": make(with_cbore=False),
    }
    checks = [
        {"id": "size", "requirement": "R1", "check": "bbox_size", "body": "*",
         "expect": [L, W, T], "tol": 0.05},
    ]
    for i, (x, y) in enumerate(pts):
        checks.append({"id": f"cbore-{i + 1}", "requirement": "R2", "check": "hole_at",
                       "body": "*", "diameter": cd, "at": [x, y, T - cdepth / 2.0],
                       "axis": "z", "through": False})
        checks.append({"id": f"clearance-{i + 1}", "requirement": "R2", "check": "hole_at",
                       "body": "*", "diameter": d, "at": [x, y, (T - cdepth) / 2.0],
                       "axis": "z"})
    spec = spec_doc("cnc", [
        {"id": "R1", "text": f"block {L} x {W} x {T} mm"},
        {"id": "R2", "text": f"2 counterbored holes {d}/{cd} x {cdepth} mm"},
    ], checks)
    return variants, spec


FAMILIES = {
    "plate": (plate_family, [
        dict(L=60, W=40, T=8, d=6.6, e=6),
        dict(L=100, W=50, T=10, d=9.0, e=8),
        dict(L=45, W=45, T=5, d=4.5, e=5),
    ]),
    "flange": (flange_family, [
        dict(OD=80, T=10, B=30, N=4, d=6.6, PCD=60),
        dict(OD=120, T=12, B=50, N=6, d=9.0, PCD=95),
        dict(OD=60, T=8, B=20, N=3, d=5.5, PCD=44),
    ]),
    "bracket": (bracket_family, [
        dict(L=50, W=30, T=5, H=40, Tu=5, r=3, d=5.5),
        dict(L=70, W=40, T=6, H=50, Tu=6, r=4, d=6.6),
        dict(L=40, W=25, T=4, H=30, Tu=4, r=2, d=4.5),
    ]),
    "enclosure": (enclosure_family, [
        dict(L=80, W=60, H=30, t=2.0),
        dict(L=120, W=80, H=40, t=2.5),
        dict(L=50, W=50, H=25, t=1.6),
    ]),
    "cbore": (cbore_family, [
        dict(L=60, W=30, T=15, d=6.6, cd=11, cdepth=6.5),
        dict(L=80, W=40, T=20, d=9.0, cd=15, cdepth=8.6),
        dict(L=40, W=20, T=10, d=4.5, cd=8, cdepth=4.4),
    ]),
}

SMALL = {"plate": 1, "flange": 1, "bracket": 1, "cbore": 1}


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    out = Path(sys.argv[1])
    small = "--small" in sys.argv
    out.mkdir(parents=True, exist_ok=True)
    manifest = []
    for fam, (fn, params) in FAMILIES.items():
        if small and fam not in SMALL:
            continue
        for n, p in enumerate(params[: SMALL[fam]] if small else params, start=1):
            variants, spec = fn(p)
            spec_name = f"{fam}-{n}.verify.json"
            (out / spec_name).write_text(json.dumps(spec, indent=2) + "\n")
            for mut, wp in variants.items():
                if small and mut not in ("ok", "benign") and mut != next(
                        m for m in variants if m not in ("ok", "benign")):
                    continue
                name = f"{fam}-{n}-{mut}.step"
                cq.exporters.export(wp, str(out / name))
                manifest.append({
                    "file": name, "spec": spec_name, "family": fam, "mutation": mut,
                    "expect": "pass" if mut in ("ok", "benign") else "fail",
                })
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"{len(manifest)} parts in {out}")


if __name__ == "__main__":
    main()
