# Status impor STEP asing dan korpus gerbang verifikasi

Diukur 2026-12-09 (Fase 0 dan 4 di [PLAN_GERBANG_VERIFIKASI.md](PLAN_GERBANG_VERIFIKASI.md)),
kernel SolidCraft/truck, build release, macOS arm64. Ini angka hasil ukur,
bukan janji: ulangi pengukuran setelah mengubah impor STEP.

## 1. Model uji NIST (33 berkas)

Sumber: *NIST CAD Models and STEP Files with PMI* (NIST MBE PMI Validation
and Conformance Testing),
<https://data.nist.gov/od/id/276B3C17848DEC5BE0531A570681E6081452>. Karya
pemerintah AS, domain publik. Berkas TIDAK disimpan di repo; unduh ulang
untuk mengulang pengukuran. Terima kasih kepada NIST.

Alat: `cargo run --release -p ducad-kernel --example step_probe -- FILE.stp`
(satu baris JSON per berkas: status, skema, waktu baca, body, validitas,
volume, face, peringatan). Batas waktu 180 detik per berkas.

| Hasil | Jumlah | Keterangan |
|---|---|---|
| Terbaca | 28 / 33 | |
| Body utama valid | 26 / 33 (79 %) | 26/32 = 81 % tanpa berkas yang hanya berisi faset |
| Semua body valid | 19 / 33 | sisanya punya body permukaan terbuka (diabaikan verify, dilaporkan) |
| Timeout > 180 s | 4 | `ctc_04` (AP203 geometri-saja dan AP242-e1), `ftc_07` AP242-e2, `stc_07` AP242-e3 |
| Tanpa solid | 1 | `ftc_08 …-tg` (hanya faset tesselasi) |
| Body utama tidak valid | 2 | `stc_06`, `stc_09` AP242-e3: sebagian face gagal di-mesh |

Waktu baca berkas yang berhasil: kebanyakan 0,2–4 s, terlama ±10 s (`ctc_02`).

Dampak ke gerbang: setiap kegagalan impor berakhir sebagai
`IMPORT_INCOMPLETE`, `INVALID_BREP`, verdict `error`, atau timeout (kode
keluar 5). **Tidak ada yang menjadi lulus palsu.** Kelemahan utama ada di
timeout: part besar dan rumit tidak bisa diverifikasi sama sekali, jadi CI
wajib memakai `--timeout`.

Volume body permukaan terbuka bisa negatif (shell tidak tertutup); body
semacam itu tidak masuk sesi verify dan dicatat di
`part.import.ignored_open_bodies`.

## 2. Korpus mutasi (81 part)

`crates/ducad-cli/tests/verify-corpus/generate.py` membuat part dengan
CadQuery/OpenCascade (CAD lain, jadi sekaligus menguji impor STEP asing)
beserta spec-nya: 5 keluarga (plate, flange, bracket, enclosure,
counterbore), 3 varian parameter per keluarga, masing-masing `ok`, `benign`
(chamfer kecil yang tidak melanggar niat), dan mutasi salah (lubang hilang,
lubang bergeser 1 mm, diameter salah, lubang buntu, satu lubang PCD diputar
3°, PCD +1 mm, dinding tipis, sisi pendek, fillet hilang, counterbore
hilang, …). `run_corpus.py` menjalankan `ducad-cli verify --json` pada
semuanya.

| Metrik | Hasil |
|---|---|
| Part rusak terdeteksi | 54 / 54 (100 %) |
| Lulus palsu (part rusak lolos) | 0 |
| Tolak palsu (part benar ditolak) | 0 / 27 |
| Waktu verify median | 0,38 s per part |

Jalankan ulang:

```sh
uv venv -p 3.12 .venv && uv pip install -p .venv cadquery
.venv/bin/python crates/ducad-cli/tests/verify-corpus/generate.py OUT/   # 81 part (--small = 12)
python3 crates/ducad-cli/tests/verify-corpus/run_corpus.py target/release/ducad-cli OUT/ --json hasil.json
```

Subset 12 part (`--small`) disimpan di `tests/verify-corpus/fixtures/` dan
dipakai `cargo test -p ducad-cli --test verify` tanpa Python.

### Catatan jujur

- Korpus dan check niat desain dibuat bersamaan oleh penulis yang sama,
  jadi angka 100 % / 0 % berisiko *overfitting*. Run pertama menolak 6 part
  counterbore yang benar (uji tembus/buntu memeriksa titik di sumbu, yang
  jatuh di dalam counterbore); setelah diperbaiki (uji cincin di kedua ujung
  lubang) run kedua bersih. Korpus dari pihak luar, atau part dari CAD
  komersial, adalah ukuran berikutnya yang lebih jujur.
- Semua part korpus berasal dari satu penulis STEP (OpenCascade 7.9). STEP
  dari SolidWorks, NX, CATIA, Creo, Onshape, dan Fusion belum diuji selain
  lewat model NIST.
- Mutasi yang tidak disebut spec (mis. lubang tambahan di tempat lain) hanya
  tertangkap bila spec memuat `hole_count`/`hole_pattern` atau gerbang
  regresi dipakai.
