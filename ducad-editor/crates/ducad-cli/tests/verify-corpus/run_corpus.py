#!/usr/bin/env python3
"""Jalankan `ducad-cli verify` pada korpus hasil generate.py dan hitung:

- deteksi: varian salah yang ditolak (verdict fail/error) / semua varian salah
- penolakan palsu: varian ok/benign yang ditolak / semua varian ok/benign
- lulus palsu: varian salah yang lolos (harus 0)

    python3 run_corpus.py path/to/ducad-cli CORPUS_DIR [--json OUT.json]

Hanya pustaka standar. Kode keluar 1 bila ada lulus palsu atau penolakan palsu.
"""

import json
import subprocess
import sys
import time
from pathlib import Path


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        sys.exit(2)
    cli, corpus = sys.argv[1], Path(sys.argv[2])
    out_json = sys.argv[sys.argv.index("--json") + 1] if "--json" in sys.argv else None
    manifest = json.loads((corpus / "manifest.json").read_text())
    rows = []
    for m in manifest:
        t0 = time.time()
        p = subprocess.run(
            [cli, "verify", str(corpus / m["file"]), "--spec", str(corpus / m["spec"]),
             "--json", "--timeout", "300"],
            capture_output=True, text=True)
        secs = time.time() - t0
        try:
            rep = json.loads(p.stdout)
        except json.JSONDecodeError:
            rep = {"verdict": f"crash(rc={p.returncode})", "checks": []}
        verdict = rep.get("verdict")
        failed = [c.get("id") or c.get("kind") for c in rep.get("checks", [])
                  if c.get("status") != "pass" and c.get("severity") != "warning"]
        failed += [f"regression:{i['metric']}" for i in
                   (rep.get("regression") or {}).get("items", []) if i.get("violation")]
        got = "pass" if verdict == "pass" else "fail"
        rows.append({**m, "verdict": verdict, "ok": got == m["expect"], "failed": failed,
                     "codes": sorted({c.get("reason_code") for c in rep.get("checks", [])
                                      if c.get("status") != "pass"}),
                     "secs": round(secs, 2), "rc": p.returncode})
        mark = "ok " if got == m["expect"] else "XX "
        print(f"{mark}{m['file']:40s} expect={m['expect']:4s} verdict={verdict:5s} "
              f"{secs:5.1f}s {','.join(failed)[:90]}")
    bad = [r for r in rows if r["expect"] == "fail"]
    good = [r for r in rows if r["expect"] == "pass"]
    caught = sum(1 for r in bad if r["verdict"] != "pass")
    false_pass = [r["file"] for r in bad if r["verdict"] == "pass"]
    false_reject = [r["file"] for r in good if r["verdict"] != "pass"]
    summary = {
        "parts": len(rows), "faulty": len(bad), "correct": len(good),
        "detected": caught, "detection_rate": round(caught / max(len(bad), 1), 4),
        "false_pass": false_pass, "false_reject": false_reject,
        "median_secs": sorted(r["secs"] for r in rows)[len(rows) // 2] if rows else 0,
    }
    print(json.dumps(summary, indent=2))
    if out_json:
        Path(out_json).write_text(json.dumps({"summary": summary, "rows": rows}, indent=2) + "\n")
    sys.exit(1 if false_pass or false_reject else 0)


if __name__ == "__main__":
    main()
