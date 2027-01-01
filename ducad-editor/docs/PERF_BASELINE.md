# Angka dasar performa

Dua sumber angka, jangan dicampur:

1. **Probe tanpa GPU** (`perf_probe`), berjalan di mesin mana pun. Mengukur
   waktu CPU `ui()` utuh, bukan waktu GPU.
2. **HUD Performa** di perangkat: palet perintah ▸ "HUD Performa".

## 1. Probe CPU

```bash
cd ducad-editor
cargo test -p ducad-app --lib perf_probe -- --ignored --nocapture
```

Mac mini (Apple Silicon), profil dev proyek ini (opt-level 1), layar
1194 × 834, median 41 frame, 2027-01-01. Model: kisi silinder dengan ukuran
berbeda-beda.

| Model | Yang diukur | Sebelum | Sesudah |
|---|---|---|---|
| 25 body, 83 rb segitiga | frame diam | 0,29 ms | 0,13 ms |
| | frame, semua body terpilih | 0,49 ms | 0,14 ms |
| 144 body, 528 rb segitiga | frame diam | 1,39 ms | 0,29 ms |
| | frame, semua body terpilih | 5,17 ms | 0,31 ms |
| | membangun garis tepi | 0,08 ms | tidak diubah |

Yang mengubah angka:

- Kotak batas mesh dihitung sekali per mesh (`BodyGeometry::mesh_bounds`).
  Sebelumnya semua vertex dipindai tiap frame untuk bayangan lantai; menurut
  profiler itu 60% waktu frame diam.
- Body yang dipilih utuh digambar lewat jalur instance dengan warna sorotan.
  Sebelumnya mesh-nya disalin dan di-hash ulang tiap frame.

Yang diukur lalu **tidak** dikerjakan karena tidak ada untungnya:

- Cache garis tepi (usulan 5.1): biayanya 0,08 ms untuk 144 body.
- Hash yang lebih cepat dari SipHash untuk unggahan GPU: 0,32 → 0,27 ms.

Mencari sumber biaya berikutnya: jalankan tes `perf_spin` (`--ignored`), lalu
`sample <pid> 4` selama ia berputar.

## 2. Perangkat

Belum pernah diukur. Isi dengan HUD Performa menyala, tiap keadaan selama
30 detik. "Diam" harus mendekati 0 frame/dtk.

| Perangkat | Model | Diam (frame/dtk) | Orbit (CPU ms, puncak) | Seret sketsa | Mode foto | Memori puncak |
|---|---|---|---|---|---|---|
| | | | | | | |
