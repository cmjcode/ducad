#!/bin/bash
# ==============================================================================
# DUCAD iOS (iPhone + iPad) — build, arsip, validasi, dan unggah ke App Store Connect
# ==============================================================================
# Pemakaian: ./build_iOS.sh [AKSI] [OPSI]
#
# Aksi rilis (lewat DUCAD.xcodeproj, skema DUCAD-iOS):
#   publish (bawaan)  Naikkan build number, arsip, ekspor .ipa, validasi, unggah
#   ipa               Sama seperti publish tetapi berhenti sebelum unggah
#   archive           Hanya membuat .xcarchive bertanda tangan
#   doctor            Periksa prasyarat (Xcode, Rust, kredensial) tanpa membangun
#   version           Cetak versi & build number berikutnya
#
# Aksi pengembangan (bundle rakitan tangan, BUKAN untuk App Store):
#   sim | run-sim     Bangun untuk Simulator / bangun lalu jalankan
#   device            Bangun .app aarch64-apple-ios (tanda tangan pengembangan)
#   check             cargo check target iOS
#   clean             Hapus artefak iOS
#   install-deps      Pasang target Rust iOS
#
# Opsi:
#   --bump <patch|minor|major>  Naikkan versi pemasaran (VERSION, Cargo.toml,
#                               pbxproj) sebelum membangun
#   --build-number <N>          Pakai build number ini (bawaan: terakhir + 1)
#   --no-upload                 publish berhenti setelah .ipa tervalidasi
#   --skip-validate             Lewati `altool --validate-app`
#   --dry-run                   Cetak rencana; tidak menulis berkas, tidak membangun
#   --debug                     Konfigurasi debug (hanya aksi pengembangan)
#   --sim-name <NAMA>           Nama simulator (bawaan: iPhone yang sudah menyala)
#   --iphone-only               Khusus iPhone (UIDeviceFamily 1)
#   --ipad-only                 Khusus iPad (UIDeviceFamily 2)
#   --bundle-id <ID>            Timpa APPLE_BUNDLE_ID
#   --team-id <ID>              Timpa APPLE_TEAM_ID
#   --help, -h
#
# Variabel (.env di root repo, lihat .env.example):
#   APPLE_TEAM_ID, APPLE_BUNDLE_ID                       identitas aplikasi
#   APPLE_API_KEY_ID, APPLE_API_ISSUER_ID,
#   APPLE_API_KEY_PATH                                   kunci API App Store Connect (disarankan)
#   APPLE_ID, APPLE_PASSWORD                             cadangan: Apple ID + app-specific password
#   APPLE_PROVIDER_PUBLIC_ID                             opsional bila akun punya >1 provider
#   IOS_BUILD_NUMBER                                     sama dengan --build-number
#   IOS_BUILD_DIR                                        folder kerja (bawaan ~/Library/Caches/ducad/ios-build)
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

for arg in "$@"; do
    case "$arg" in
        --help|-h)
            sed -n '3p;5,43p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
    esac
done

chmod +x "$SCRIPT_DIR/build_ipad.sh" 2>/dev/null || true

export DUCAD_IOS_LABEL="iOS"
export DUCAD_IOS_DEFAULT_FAMILY="universal"
export IOS_BUILD_DIR="${IOS_BUILD_DIR:-$HOME/Library/Caches/ducad/ios-build}"

exec "$SCRIPT_DIR/build_ipad.sh" "$@"
