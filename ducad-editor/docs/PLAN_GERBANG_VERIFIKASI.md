# Rencana Gerbang Verifikasi dan Rilis Part (DuCAD Verify)

Dokumen ini merencanakan fokus produk baru DuCAD: menjadi **gerbang
verifikasi independen** untuk part mekanik, terutama part yang dibuat agen AI.
Generator part sudah ramai (SolidCraft, vcad, aicad-mcp, FreeCAD MCP, Onshape
MCP, CadQuery/build123d). Yang belum dipegang siapa pun adalah langkah
sesudahnya: membuktikan part itu benar, bisa dibuat, dan boleh dikirim ke
bengkel.

**Status:** Fase 0–6 diimplementasikan 2026-12-09 di branch `feat/verify-gate` (editor) dan `feat/verify-api` (server), belum di-commit; status, penyimpangan, dan sisa pekerjaan di §11. Keputusan: [ADR 0013](adr/0013-gerbang-verifikasi.md).  
**Cakupan:** `ducad-engine`, `ducad-cli`, `ducad-mcp`, `ducad-kernel` (impor
STEP), `docs/ci`, dan pada fase akhir `DUCAD-SERVER`.  
**Bukan tujuan rencana ini:** menambah fitur pemodelan, mengejar paritas GUI
dengan Shapr3D, photoreal, ink, atau membangun generator text-to-CAD sendiri.
Scope freeze 0.8.x tetap berlaku untuk semua itu.

## 1. Masalah yang diselesaikan

1. Agen menyatakan "selesai" padahal geometri salah secara diam-diam: lubang
   hilang, dimensi meleset, dinding terlalu tipis. "Kode berjalan" tidak
   membuktikan niat desain terjaga.
2. Bengkel menerima STEP dari pelanggan non-ahli dan baru tahu berkasnya
   bermasalah setelah waktu quoting terbuang.
3. Tim hardware menyimpan part di git, tetapi tidak punya padanan "tes" yang
   menggagalkan PR ketika geometri berubah di luar toleransi.

Satu kalimat produk: **berkas part masuk, keluar vonis lulus/gagal yang bisa
dibaca mesin, beralasan, bersitasi, dan bertanda tangan, plus paket rilis
manufaktur bila lulus.**

## 2. Yang sudah ada (jangan dibangun ulang)

Hasil pembacaan kode per 0.8.3:

| Kemampuan | Lokasi | Catatan |
|---|---|---|
| Mesin check deterministik, ~30 jenis `Check` | `crates/ducad-engine/src/check/{types,run,dfm,holes}.rs` | Valid, Volume, BboxSize, Mass, MinWall, HoleCount, Clearance, NoInterference, MinDraftAngle, MaxOverhang, MinInternalRadius, HoleDepthRatio, HoleWeb, ThreadEngagement, Fit, GeneralTolerance, cek FEA |
| Paket aturan bersitasi | `crates/ducad-engine/rules/*.json`, `check/rules.rs` | `dfm-cnc`, `dfm-fdm`, `dfm-injection`, `dfm-sheet-metal`, `fea-safety`, `iso-2768` |
| Severity error/warning, `requirement`, `citation`, `rule` per hasil | `check/types.rs` (`CheckItem`, `CheckResult`) | Dasar keterlacakan sudah ada |
| `ducad-cli check` (kode keluar 3 bila gagal) | `crates/ducad-cli/src/cmd/check.rs` | Hanya menerima `.ducad` |
| `ducad-cli diff` param, op, volume body, dampak lembar/check | `cmd/diff.rs`, `ducad-engine/src/diff.rs` | Kode keluar 1 untuk perbedaan apa pun, tanpa ambang |
| `ducad-cli build` artefak + `report.json` + `--release` | `cmd/build.rs`, `ducad-engine/src/package.rs` | STEP, STL, PDF gambar, BOM, paket desain |
| Persetujuan manusia terikat tanda tangan desain | `cmd/release.rs`, `ducad-engine/src/brief.rs` | Kode keluar 4 |
| Tool agen `run_checks`, `set_checks`, `import_step`, `measure`, `query_geometry` | `ducad-engine/src/tooling.rs`, `crates/ducad-mcp` | |
| Template CI | `docs/ci/ducad-build.yml`, `docs/ci/README.md` | Disalin manual, bukan Action terbitan |
| Verifikasi tanda tangan Ed25519/Minisign + `sha2` | `crates/ducad-update` | Bisa dipakai ulang untuk atestasi |

## 3. Celah yang harus ditutup

| # | Celah | Bukti di kode |
|---|---|---|
| C1 | Masukan asing: `check`/`diff`/`build` hanya membuka `.ducad` atau OpFile | `cmd/mod.rs::open_part` memanggil `Session::from_file` saja |
| C2 | Impor STEP dari CAD lain belum terbukti | `docs/FORMAT_MATRIX.md`: "terbatas (impor dari CAD lain)", "satu shape (body majemuk)", "belum ada fixture dari CAD lain" |
| C3 | Kontrak niat menempel di part | Check tersimpan di `design.checks`; generator bisa mengubah check bersama geometri. `--checks` ada, tetapi tanpa format spec berversi |
| C4 | Check "fitur yang diminta memang ada" masih tipis | Hanya `HoleCount` dan `BodyCount`. Belum ada posisi lubang, jarak antar-fitur, keberadaan face datar/silinder di lokasi tertentu |
| C5 | Diff bukan gerbang regresi | `DesignDiff::is_empty()` menentukan kode keluar; tidak ada kebijakan ambang, dan part tanpa oplog (STEP) belum punya jalur |
| C6 | Laporan belum jadi kontrak | `Report` di `cmd/build.rs` bersifat privat, tanpa `schema_version`, tanpa hash masukan, tanpa versi mesin/paket aturan |
| C7 | Pesan hasil check hanya bahasa Indonesia | Komentar `CheckResult.message`: "Bahasa Indonesia, menyebut angka". Tidak ada kode alasan mesin per hasil |
| C8 | Tidak ada atestasi | Tidak ada yang menandatangani vonis; pihak ketiga tidak bisa memercayai laporan tanpa menjalankan ulang |
| C9 | Distribusi | Belum ada GitHub Action terbitan, tool MCP `verify`, atau API terhos |

## 4. Rancangan

### 4.1 Tiga artefak baru

1. **Spec verifikasi** (`*.verify.json`), berdiri sendiri dan berversi. Ditulis
   manusia atau perencana, bukan oleh generator geometri.

   ```json
   {
     "schema": "ducad.verify/1",
     "units": "mm",
     "process": "cnc",
     "rule_packs": [{ "pack": "dfm-cnc", "vars": { "min_wall": 1.5 } }],
     "requirements": [{ "id": "R1", "text": "4 lubang M6 pada PCD 60" }],
     "checks": [
       { "id": "holes", "requirement": "R1", "check": "hole_count",
         "body": "*", "diameter": 6.6, "expect": 4 }
     ],
     "regression": { "volume_pct": 0.5, "bbox_mm": 0.05, "mass_pct": 1.0,
                     "allow_removed_bodies": false }
   }
   ```

   `checks` memakai tipe `CheckItem` yang sudah ada apa adanya, dan
   `rule_packs` memakai `RulePackRef`. Tidak ada bahasa aturan baru.

2. **Laporan verifikasi** (`verify-report.json`), kontrak publik berversi:
   `schema: "ducad.verify-report/1"`, vonis `pass | fail | error`, hash SHA-256
   setiap masukan (part, spec, baseline), versi `ducad-engine`, versi tiap
   paket aturan, daftar hasil check dengan **kode alasan stabil**
   (`reason_code`), nilai terukur, nilai diharapkan, lokasi 3D, dan ringkasan
   regresi bila ada baseline. JSON Schema-nya diterbitkan lewat
   `ducad-cli schema --verify-report`.

3. **Atestasi** (`verify-report.json.sig`): tanda tangan Ed25519 atas laporan
   kanonik. Kunci lokal untuk pemakaian mandiri, kunci layanan untuk API
   terhos. Verifikasi offline lewat `ducad-cli verify --check-attestation`.

### 4.2 Perintah baru

```
ducad-cli verify <PART> --spec SPEC.verify.json
                 [--baseline PART_LAMA] [--out DIR] [--json]
                 [--sign KEYFILE] [--package]
```

- `<PART>` boleh `.ducad`, `.ops.json`, `.step`, atau `.stp`.
- Urutan kerja: muat part, validasi B-rep, kembangkan paket aturan, jalankan
  check, bandingkan dengan baseline memakai kebijakan `regression`, tulis
  laporan, tanda tangani bila diminta, lalu bila `--package` dan lulus, panggil
  jalur `build` yang ada untuk STEP + gambar kerja + BOM.
- Kode keluar mengikuti konvensi yang berlaku: `0` lulus, `1` part gagal
  dimuat/direplay, `2` salah pakai, `3` check atau regresi gagal. Laporan
  selalu ditulis; artefak paket tidak ditulis bila gagal.
- `check`, `diff`, dan `build` tidak diubah perilakunya. `verify` adalah
  orkestrator di atasnya.

### 4.3 Penempatan kode

| Baru | Lokasi | Alasan |
|---|---|---|
| `VerifySpec`, `VerifyReport`, `RegressionPolicy`, `run_verify()` | `crates/ducad-engine/src/verify.rs` (modul baru) | Satu mesin untuk CLI, MCP, dan server (ADR 0010) |
| Pemuat part serbaguna `open_any()` | `crates/ducad-engine/src/session.rs` + `cmd/mod.rs` | STEP dibungkus menjadi sesi tanpa oplog lewat jalur `import_step_tool` |
| Check baru | `check/types.rs`, `check/run.rs`, `check/holes.rs` | Mengikuti pola check yang ada |
| `reason_code` + pesan dwibahasa | `check/types.rs`, `check/run.rs` | Menutup C7 |
| Atestasi | `crates/ducad-engine/src/attest.rs`, memakai ulang kripto dari `ducad-update` (ekstrak ke modul bersama bila perlu) | Menutup C8 |
| `cmd/verify.rs` | `crates/ducad-cli/src/cmd/` | |
| Tool `verify` | `ducad-engine/src/tooling.rs`, `crates/ducad-mcp/src/tools.rs` | Agen wajib memanggilnya sebelum menyatakan selesai |
| Action | repo terpisah `ducad-verify-action` + `docs/ci/ducad-verify.yml` | Distribusi |
| API + metering | `DUCAD-SERVER/src` | Fase terakhir |

## 5. Fase kerja

Perkiraan durasi adalah tebakan untuk satu pengembang dan harus dikoreksi
setelah Fase 0.

### Fase 0: Bukti kelayakan (1 minggu)

Tujuan: memastikan asumsi terberat sebelum menulis fitur.

- Kumpulkan korpus STEP asing: minimal 30 berkas dari FreeCAD, CadQuery,
  build123d, Onshape, Fusion, SolidWorks, dan keluaran SolidCraft/vcad. Simpan
  di `crates/ducad-kernel/tests/fixtures/step-foreign/` beserta asal dan lisensi.
- Ukur: berapa yang terbaca `KernelShape::read_step`, berapa yang lolos
  `Check::Valid`, berapa yang volumenya cocok dengan nilai sumber (1e-4 relatif).
- Ukur apakah check DFM yang ada berjalan pada body impor, karena mereka bekerja
  di atas `FaceInfo`/`EdgeInfo`/mesh dan seharusnya tidak butuh oplog.
- Catat hasil di `docs/STATUS_IMPOR_STEP.md`.

**Gerbang lanjut:** minimal 80% korpus prismatik terbaca dan valid. Bila di
bawah itu, Fase 1 didahului perbaikan impor dan lingkup "masukan dari mana
saja" disempitkan secara jujur di dokumentasi.

### Fase 1: `verify` untuk part DuCAD dan STEP (2-3 minggu)

- `verify.rs`: `VerifySpec` (serde + schemars, `deny_unknown_fields` di tingkat
  atas), `run_verify()`, `VerifyReport` dengan `schema_version`.
- `open_any()`: deteksi ekstensi; STEP menjadi sesi berisi body impor.
  Body majemuk dipecah menjadi body per solid agar `BodySel` bermakna, dengan
  nama deterministik `body-1..n` terurut menurut volume lalu centroid.
- `cmd/verify.rs` + hash masukan (`sha2` sudah di workspace).
- `ducad-cli schema --verify-spec` dan `--verify-report`.
- Tes: `crates/ducad-cli/tests/verify.rs`: lulus, gagal check (kode 3), STEP
  rusak (kode 1), spec tidak valid (kode 2), keluaran byte-identik untuk
  masukan sama (determinisme, memakai `SOURCE_DATE_EPOCH`).

**Selesai bila:** satu STEP dari CadQuery dan satu `.ducad` diverifikasi
terhadap spec yang sama dan menghasilkan laporan dengan skema yang sama.

### Fase 2: Check niat dan kode alasan (2 minggu)

Menutup C4 dan C7. Ini inti pembeda terhadap kegagalan diam-diam.

- Check baru, semuanya terukur pada geometri tanpa oplog:
  - `hole_at`: lubang diameter `d` pada posisi `[x,y,z]` dan arah sumbu, dengan
    toleransi posisi.
  - `hole_pattern`: N lubang pada PCD atau grid, memverifikasi jarak antar-pusat.
  - `feature_distance`: jarak antara dua fitur terpilih (sumbu-sumbu,
    bidang-bidang, sumbu-bidang).
  - `planar_face_at`: face datar dengan normal tertentu melewati titik tertentu
    dan luas minimum, untuk bidang pasang.
  - `symmetry`: body simetris terhadap bidang, toleransi volume selisih.
  - `through_hole`: lubang benar-benar tembus, bukan buntu.
- `reason_code` stabil per hasil (`HOLE_MISSING`, `WALL_TOO_THIN`,
  `DRAFT_INSUFFICIENT`, ...) didaftarkan di satu enum, terdokumentasi di
  `docs/KODE_VERIFIKASI.md`, dan dijaga tes agar tidak berubah diam-diam.
- Pesan dwibahasa EN/ID lewat `ducad-i18n`; laporan JSON memuat keduanya atau
  mengikuti `--lang`.
- Tes properti (`proptest` sudah di workspace): part dengan lubang dihapus
  secara acak harus selalu gagal `hole_pattern`.

**Selesai bila:** korpus "kegagalan diam-diam" (Fase 5) terdeteksi minimal 90%.

### Fase 3: Gerbang regresi (1-2 minggu)

Menutup C5.

- `RegressionPolicy` dievaluasi di atas `DesignDiff` yang ada: ambang volume,
  bbox, massa, pusat massa, jumlah body, jumlah lubang per diameter.
- Jalur tanpa oplog: dua STEP dibandingkan secara geometri saja (volume
  ditambah/dikurangi lewat boolean yang sudah dipakai `diff`, dicocokkan
  menurut body terdekat).
- Hasil masuk `VerifyReport.regression` dengan render diff SVG/PNG yang sudah
  ada (`render_diff_svg`).
- `ducad-cli diff` mendapat `--policy FILE` opsional; tanpa itu perilakunya
  tetap.

**Selesai bila:** mengubah satu parameter di luar toleransi menggagalkan
`verify --baseline`, dan perubahan di dalam toleransi lulus dengan catatan.

### Fase 4: Atestasi dan paket rilis (1-2 minggu)

Menutup C6 dan C8.

- Serialisasi kanonik laporan (kunci terurut, tanpa spasi variatif), tanda
  tangan Ed25519, `ducad-cli verify --check-attestation REPORT`.
- `ducad-cli keygen` untuk kunci lokal; kunci tidak pernah ditulis ke repo.
- `--package`: bila lulus, hasilkan STEP + gambar kerja ISO + BOM lewat jalur
  `build`, dan sertakan laporan bertanda tangan di dalam paket. Untuk STEP
  asing tanpa lembar tersimpan, pakai `drawing_auto.rs` (4 tampak + potongan +
  dimensi otomatis).
- ADR baru `docs/adr/0013-gerbang-verifikasi.md`: mengapa vonis terpisah dari
  persetujuan manusia (`release` tetap tindakan manusia, kode keluar 4).

**Selesai bila:** pihak ketiga dapat memverifikasi laporan dan hash STEP tanpa
menjalankan ulang pemeriksaan.

### Fase 5: Bukti dan distribusi (2-3 minggu)

Menutup C9. Tanpa fase ini fitur tidak akan ditemukan orang.

- **Korpus kegagalan diam-diam:** 50+ pasangan part benar dan salah (lubang
  hilang, dimensi meleset 1 mm, fillet lupa, dinding tipis) yang dibuat lewat
  CadQuery/build123d. Terbitkan angka deteksi di landing page lewat
  `scripts/sync-from-studio.py`, supaya klaim selalu bersumber dari tes.
- **Tool MCP `verify`:** agen mana pun (termasuk yang memodelkan di CAD lain)
  mengirim STEP + spec dan menerima laporan. Prompt `model_part` diubah agar
  menyatakan selesai hanya setelah `verify` lulus.
- **GitHub Action `ducad-verify-action`:** unduh biner rilis, jalankan pada
  berkas yang berubah, tulis komentar PR berisi tabel check dan gambar diff,
  unggah laporan sebagai artefak.
- Dokumentasi: `docs/GUIDE_EN.md` bagian Verify, `docs/ci/README.md`, dan
  contoh repo publik berisi tiga part dengan spec.

**Selesai bila:** repo contoh menggagalkan PR yang menghapus satu lubang, dan
orang luar bisa memasangnya dalam waktu di bawah 10 menit.

### Fase 6: API terhos dan penagihan (3-4 minggu, setelah ada pemakai)

Jangan dimulai sebelum Fase 5 menunjukkan pemakaian nyata.

- `DUCAD-SERVER`: `POST /api/v1/verify` (multipart: part, spec, baseline),
  dijalankan di proses pekerja terisolasi dengan batas waktu, memori, dan
  ukuran berkas, karena STEP dari pihak luar adalah masukan tak tepercaya.
- Tabel `verify_runs` (pengguna, hash, durasi, vonis) sebagai dasar metering;
  kuota per `license_tier` mengikuti pola kuota sync yang ada.
- Laporan ditandatangani kunci layanan; kunci publik diterbitkan.
- Pembayaran lewat merchant of record; server saat ini belum punya pembayaran.
- Tinjauan keamanan khusus sebelum dibuka ke publik.

## 6. Model bisnis yang ditopang

| Lapisan | Lisensi | Harga |
|---|---|---|
| `ducad-cli verify` lokal, Action untuk repo publik | AGPL-3.0 | Gratis |
| Action untuk repo privat, paket aturan lanjutan, atestasi kunci layanan | Komersial | Per seat CI per bulan |
| API terhos | Layanan | Per verifikasi |
| Menanam mesin verifikasi ke produk tertutup (portal quoting bengkel) | Lisensi komersial ganda | Per kontrak |

Keputusan terbuka: apakah paket aturan lanjutan ditutup atau tetap terbuka.
Rekomendasi: tetap terbuka, tagih atestasi dan layanan, karena kepercayaan pada
vonis bergantung pada aturan yang bisa diaudit.

## 7. Risiko

| Risiko | Dampak | Mitigasi |
|---|---|---|
| Impor STEP asing lemah di kernel truck | Janji "masukan dari mana saja" gagal | Fase 0 sebagai gerbang; terbitkan matriks kompatibilitas jujur; `error` bukan `pass` bila berkas tidak terbaca penuh |
| Vonis lulus palsu | Kepercayaan hilang, ini risiko terbesar | Check yang tidak bisa diukur berstatus `error`, tidak pernah `pass`; korpus kegagalan diam-diam di CI; setiap `pass` menyebut apa saja yang TIDAK diperiksa |
| Laporan dianggap jaminan manufaktur | Tanggung jawab hukum | Kalimat lingkup tetap di setiap laporan; atestasi menyatakan "check X dijalankan pada berkas berhash Y", bukan "part ini benar" |
| Body dari STEP tanpa nama | Spec tidak bisa menunjuk body | Penamaan deterministik (Fase 1) + selektor geometris (`body` berdasarkan bbox/volume) |
| Lingkup melebar ke fitur modeling | Fokus hilang | Setiap PR harus menutup salah satu celah C1-C9 |
| Pemain besar menambahkan fitur serupa | Diferensiasi menyempit | Netral terhadap generator, terbuka, bisa diaudit, berjalan offline |

## 8. Ukuran keberhasilan

- Fase 0: persentase korpus STEP asing yang terbaca dan valid.
- Fase 2: persentase kegagalan diam-diam yang terdeteksi; target minimal 90%
  dengan nol lulus palsu pada korpus benar.
- Fase 5: jumlah repo luar yang memasang Action; waktu pasang di bawah 10 menit.
- Fase 6: verifikasi berbayar per bulan.

## 9. Gerbang mutu per PR

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p ducad-engine -p ducad-cli
cargo test -p ducad-ui --test ui_glyph_coverage   # bila ada teks UI baru
```

Aturan yang tetap berlaku: tanpa `unwrap/expect/panic` di kode produksi (ADR
0009), satu mesin oplog untuk semua permukaan (ADR 0010), dan keluaran
deterministik untuk masukan dan tanggal yang sama.

## 10. Urutan yang disarankan

Fase 0, lalu 1, lalu 2. Tiga fase itu sudah cukup untuk demo publik yang
membedakan DuCAD. Fase 3 dan 4 menyusul sesuai siapa yang pertama datang: tim
hardware butuh regresi, bengkel butuh atestasi. Fase 5 dikerjakan sebagian
sejak Fase 2 selesai, karena korpus bukti juga menjadi tes regresi mesin.

## 11. Status implementasi (2026-12-09)

Referensi pengguna: [VERIFY.md](VERIFY.md). Angka impor STEP dan korpus:
[STATUS_IMPOR_STEP.md](STATUS_IMPOR_STEP.md).

| Fase | Status | Bukti |
|---|---|---|
| 0 Bukti kelayakan | Selesai. NIST: 28/33 terbaca, 26/33 body utama valid, 4 timeout, 0 lulus palsu | `ducad-kernel/examples/step_probe.rs`, STATUS_IMPOR_STEP.md |
| 1 `verify` DuCAD + STEP | Selesai | `ducad-engine/src/verify.rs`, `ducad-cli/src/cmd/verify.rs`, `tests/verify.rs` |
| 2 Check niat + kode alasan | Selesai: `hole_at`, `hole_pattern`, `feature_distance`, `planar_face_at`, `symmetry`; kode alasan stabil + teks dwibahasa | `check/intent.rs`, `verify::reason_code` |
| 3 Gerbang regresi | Selesai: volume, bbox, pusat massa, inventaris lubang, himpunan body, perubahan op | `verify::regression` |
| 4 Atestasi + paket | Selesai: Ed25519, `keygen`, `--check-attestation`, `--package` hanya bila lulus | `ducad-cli/src/attest.rs` |
| 5 Bukti + distribusi | Sebagian: korpus 81 part (deteksi 54/54, tolak palsu 0/27), tool MCP `verify`, prompt `model_part`, action, dokumen | `verify-corpus/`, `ducad-mcp/src/tools.rs`, `.github/actions/ducad-verify` |
| 6 API terhos | Sebagian: endpoint, kuota per tier, `verify_runs`, tanda tangan layanan; **tanpa pembayaran** | `DUCAD-SERVER/src/verify/` |

### Penyimpangan dari rancangan

- Atestasi ada di `ducad-cli/src/attest.rs`, bukan `ducad-engine`: engine
  tetap bebas `ring`; engine hanya menghitung SHA-256 masukan.
- `open_any()` menjadi `verify::load_part` + `verify::session_from_step` +
  `verify::session_from_op_file`; replay OpFile `ducad-cli build` kini
  memakai fungsi engine yang sama.
- Check niat ada di modul baru `check/intent.rs`, bukan `check/holes.rs`.
  Syarat tembus/buntu menjadi field `through` pada `hole_at`/`hole_pattern`,
  bukan check tersendiri.
- Tool MCP `verify` ada di `ducad-mcp/src/tools.rs` saja (butuh pagar path
  root server), bukan di `tooling.rs`; jadi belum tersedia di jembatan live
  GUI (`--attach`).
- Action berada di repo utama (`.github/actions/ducad-verify`), bukan repo
  terpisah; dipanggil `cmjcode/ducad/.github/actions/ducad-verify@<tag>`.
- Fase 6 dikerjakan sebelum Fase 5 menunjukkan pemakaian nyata (bertentangan
  dengan saran §5), atas permintaan "kerjakan semua". Endpoint aman
  dibiarkan nonaktif: tanpa `ducad-cli` di image ia menjawab 503.
- Server menjalankan binari `ducad-cli` sebagai proses terpisah (environment
  kosong, folder sementara, timeout, semafor), bukan menautkan engine:
  aturan `Cargo.toml` server melarang crate editor masuk graf server.
- Laporan Markdown dipindah ke engine (`verify::report_markdown`) supaya CLI,
  MCP, dan server menghasilkan teks yang sama.

### Belum dikerjakan

- Pembayaran/merchant of record: tidak bisa dibangun tanpa akun merchant;
  tier Pro tetap diberikan manual (`ducad-server set-tier`).
- Tinjauan keamanan khusus endpoint publik (parser STEP pada masukan tak
  tepercaya; batas memori proses belum dipasang, hanya waktu dan ukuran).
- Gambar diff di komentar PR; repo contoh publik tiga part; sinkron angka
  korpus ke landing page (`scripts/sync-from-studio.py`).
- Uji dengan STEP dari SolidWorks/NX/CATIA/Creo/Onshape/Fusion selain model
  NIST; korpus dari pihak luar (risiko *overfitting*, lihat STATUS_IMPOR_STEP.md).
- Timeout impor STEP untuk part besar (4/33 NIST): perbaikan di kernel.
- `message` check berbahasa Indonesia; pengguna luar membaca `reason`.
- Action belum dijalankan di GitHub sungguhan (skrip intinya diuji lokal
  pada repo git sementara); rilis `ducad-tools` berikutnya harus memuat
  `ducad-cli` versi ini agar action bisa dipakai.

