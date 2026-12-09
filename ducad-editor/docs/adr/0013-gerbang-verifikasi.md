# ADR 0013 — Gerbang verifikasi (DuCAD Verify)

**Status**: Diterima · **Tanggal**: 2026-12-09 · **Cakupan**: `ducad-engine::verify`,
`ducad-engine::check::intent`, `ducad-kernel` (impor STEP per solid),
`ducad-cli verify|keygen|schema`, tool MCP `verify`, action
`.github/actions/ducad-verify`

## Konteks

Generator CAD (agent AI, konfigurator, skrip) makin banyak, tetapi tidak ada
alat independen yang menjawab "apakah part ini sesuai niat yang tertulis,
dan boleh dirilis?" untuk part buatan sistem apa pun. Check DUCAD sampai
sekarang hanya jalan di dalam sesi DUCAD dan bergantung pada oplog. Rencana
lengkap dan analisis celah: [PLAN_GERBANG_VERIFIKASI.md](../PLAN_GERBANG_VERIFIKASI.md).

## Keputusan

1. **Spec terpisah dari part.** Niat desain ditulis di `*.verify.json`
   (`ducad.verify/1`), bukan di part dan bukan oleh generatornya. Format
   check sama dengan `design.checks` (satu bahasa check, ADR 0010), ditambah
   `requirements`, `rule_packs`, dan `regression`. Field tak dikenal ditolak.
2. **Ukur B-rep, bukan riwayat.** Check niat baru (`hole_at`,
   `hole_pattern`, `feature_distance`, `planar_face_at`, `symmetry`) membaca
   face kernel (silinder cekung, bidang) sehingga berlaku untuk STEP asing
   tanpa oplog. STEP dimuat per solid (`KernelShape::step_bodies`, tanpa
   penyatuan) menjadi `Session::from_foreign_bodies`; body permukaan terbuka
   diabaikan dan dilaporkan.
3. **Error tidak pernah lulus.** Part tak terbaca → verdict `error` (kode
   keluar 1) dengan laporan tetap ditulis; check yang tak bisa diukur →
   `NOT_EVALUATED`, dihitung gagal. Peringatan impor selain body terbuka →
   `IMPORT_INCOMPLETE` (severity error).
4. **Laporan deterministik dan bisa diaudit.** `ducad.verify-report/1`
   tanpa cap waktu atau path mesin; memuat SHA-256 setiap masukan, versi
   engine, `scope`, dan `not_checked` (apa yang TIDAK diperiksa). Kode alasan
   (`reason_code`) stabil: kode yang terbit tidak diganti maknanya. Skema
   JSON laporan disimpan di `ducad-engine/schema/verify-report.schema.json`
   dan diuji terhadap laporan nyata.
5. **Kriptografi tanda tangan di CLI, bukan engine.** Tanda tangan Ed25519
   (`ducad.verify-attestation/1`, JSON kanonik, `ring`) ada di
   `ducad-cli/src/attest.rs`. Engine hanya menghitung SHA-256 masukan
   (`sha2`). Kunci privat tidak pernah masuk laporan; `keygen` menolak
   menimpa dan menulis `.key` bermode 0600.
6. **Satu implementasi untuk semua permukaan.** CLI, tool MCP `verify`,
   action GitHub, dan layanan ter-hosting memanggil `ducad_engine::verify`
   (`run_verify`, `load_part`, `report_markdown`) atau binari `ducad-cli`;
   laporan untuk masukan yang sama identik byte per byte.
7. **Gerbang CLI gratis dan terbuka.** `verify` tidak dikunci tier lisensi;
   layanan ter-hosting (antrian, tanda tangan layanan, kuota) adalah tempat
   tier berlaku.

## Akibat

- Kode keluar `verify`: 0 lulus, 1 part tak termuat, 2 salah pakai, 3 gagal
  atau atestasi tidak sah, 5 timeout (`--timeout`, watchdog proses).
- Kemampuan gerbang dibatasi impor STEP kernel: 4 dari 33 model NIST
  timeout, 2 punya face yang gagal di-mesh ([STATUS_IMPOR_STEP.md](../STATUS_IMPOR_STEP.md)).
  Kegagalan itu menjadi `fail`/`error`, tidak pernah lulus palsu.
- Gerbang regresi (`--baseline`) membandingkan volume, kotak pembatas, pusat
  massa, inventaris lubang, dan himpunan body; lubang yang berpindah tanpa
  mengubah semua itu hanya tertangkap check `hole_at`.
- PMI/GD&T di STEP belum dibaca; toleransi harus ditulis di spec.
- `message` check masih berbahasa Indonesia (konvensi engine); `reason`
  dwibahasa menjadi teks resmi untuk pengguna luar.
- `ops.schema.json` ikut berubah karena jenis check baru adalah bagian
  `CheckItem`.
