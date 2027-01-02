#!/bin/bash
# ==============================================================================
# DUCAD iPadOS — build, arsip, dan unggah ke App Store Connect / TestFlight
# ==============================================================================
# Pemakaian: ./build_ipad.sh [AKSI] [OPSI]
#
# Aksi rilis (lewat DUCAD.xcodeproj, skema DUCAD-iOS):
#   publish (bawaan)  Naikkan build number, arsip, ekspor .ipa, validasi, unggah
#   ipa               Sama seperti publish tetapi berhenti sebelum unggah
#   archive           Hanya membuat .xcarchive bertanda tangan
#   doctor            Periksa prasyarat (Xcode, Rust, kredensial) tanpa membangun
#   version           Cetak versi & build number berikutnya
#
# Aksi pengembangan (bundle rakitan tangan, BUKAN untuk App Store):
#   sim | run-sim     Bangun untuk iPad Simulator / bangun lalu jalankan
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
#   --sim-name <NAMA>           Nama simulator (bawaan: iPad yang sudah menyala)
#   --iphone                    Sertakan iPhone (UIDeviceFamily 1,2); run-sim
#                               memilih simulator iPhone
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
#   IOS_BUILD_NUMBER / IPAD_BUILD_NUMBER  sama dengan --build-number
#   IOS_BUILD_DIR / IPAD_BUILD_DIR        folder kerja (bawaan ~/Library/Caches/ducad/ipad-build)
#
# Versi:
#   CFBundleShortVersionString = berkas VERSION (satu sumber dengan desktop).
#   CFBundleVersion            = apple/ios/BUILD_NUMBER, naik +1 tiap arsip.
#   Keduanya diberikan ke xcodebuild lewat baris perintah; project.pbxproj
#   tidak diubah kecuali oleh --bump (MARKETING_VERSION saja).
# ==============================================================================

set -euo pipefail

# --- 1. Direktori -------------------------------------------------------------
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ -f "$SCRIPT_DIR/Cargo.toml" ]; then
    EDITOR_DIR="$SCRIPT_DIR"
    ROOT_DIR="$(dirname "$SCRIPT_DIR")"
elif [ -d "$SCRIPT_DIR/ducad-editor" ]; then
    EDITOR_DIR="$SCRIPT_DIR/ducad-editor"
    ROOT_DIR="$SCRIPT_DIR"
else
    echo "[ERROR] build_ipad.sh harus berada di root repo atau di ducad-editor/" >&2
    exit 1
fi
cd "$EDITOR_DIR"

# --- 2. Keluaran --------------------------------------------------------------
if [ -t 2 ]; then
    RED='\033[0;31m'; GREEN='\033[0;32m'; BLUE='\033[0;34m'; YELLOW='\033[1;33m'
    CYAN='\033[0;36m'; BOLD='\033[1m'; NC='\033[0m'
else
    RED=''; GREEN=''; BLUE=''; YELLOW=''; CYAN=''; BOLD=''; NC=''
fi
print_status()  { printf '%b[INFO]%b %s\n' "$BLUE" "$NC" "$1" >&2; }
print_success() { printf '%b[OK]%b %s\n' "$GREEN" "$NC" "$1" >&2; }
print_warning() { printf '%b[PERINGATAN]%b %s\n' "$YELLOW" "$NC" "$1" >&2; }
print_error()   { printf '%b[ERROR]%b %s\n' "$RED" "$NC" "$1" >&2; }
die()           { print_error "$1"; exit "${2:-1}"; }

# --- 3. .env ------------------------------------------------------------------
ENV_FILE=""
for candidate in "$ROOT_DIR/.env" "$EDITOR_DIR/.env"; do
    if [ -f "$candidate" ]; then
        ENV_FILE="$candidate"
        break
    fi
done
if [ -n "$ENV_FILE" ]; then
    set -a
    # shellcheck disable=SC1090
    . "$ENV_FILE"
    set +a
fi

APPLE_ID="${APPLE_ID:-}"
APPLE_PASSWORD="${APPLE_PASSWORD:-}"
APPLE_TEAM_ID="${APPLE_TEAM_ID:-}"
APPLE_BUNDLE_ID="${APPLE_BUNDLE_ID:-}"
APPLE_API_KEY_ID="${APPLE_API_KEY_ID:-}"
APPLE_API_ISSUER_ID="${APPLE_API_ISSUER_ID:-}"
APPLE_API_KEY_PATH="${APPLE_API_KEY_PATH:-}"
APPLE_PROVIDER_PUBLIC_ID="${APPLE_PROVIDER_PUBLIC_ID:-}"

DUCAD_IOS_LABEL="${DUCAD_IOS_LABEL:-iPad}"
DUCAD_IOS_DEFAULT_FAMILY="${DUCAD_IOS_DEFAULT_FAMILY:-pbxproj}"

# --- 4. Konstanta -------------------------------------------------------------
APP_NAME="DuCAD"
BIN_NAME="ducad"
PKG_NAME="ducad-app"
XCODEPROJ="$EDITOR_DIR/DUCAD.xcodeproj"
PBXPROJ="$XCODEPROJ/project.pbxproj"
SCHEME="DUCAD-iOS"
VERSION_FILE="$ROOT_DIR/VERSION"
BUILD_FILE="$EDITOR_DIR/apple/ios/BUILD_NUMBER"
PLIST_SOURCE="$EDITOR_DIR/apple/ios/Info.plist"
DIST_IOS_DIR="$EDITOR_DIR/dist/ios"
# Arsip & ekspor dikerjakan di volume APFS lokal: di exFAT/SMB macOS menulis
# berkas AppleDouble `._*` ke dalam bundle dan codesign menolaknya
# ("resource fork, Finder information, or similar detritus not allowed").
WORK_DIR="${IOS_BUILD_DIR:-${IPAD_BUILD_DIR:-$HOME/Library/Caches/ducad/ipad-build}}"
ARCHIVE_PATH="$WORK_DIR/DUCAD-iOS.xcarchive"
EXPORT_DIR="$WORK_DIR/export"
LOG_DIR="$WORK_DIR/logs"

IOS_ARM_TARGET="aarch64-apple-ios"
if [ "$(uname -m)" = "arm64" ]; then
    IOS_SIM_TARGET="aarch64-apple-ios-sim"
else
    IOS_SIM_TARGET="x86_64-apple-ios"
fi

ACTION="publish"
BUMP_KIND=""
BUILD_NUMBER_OVERRIDE="${IOS_BUILD_NUMBER:-${IPAD_BUILD_NUMBER:-}}"
DO_UPLOAD=1
DO_VALIDATE=1
DRY_RUN=0
BUILD_MODE="release"
CUSTOM_SIM_NAME=""
DEVICE_FAMILY_MODE="$DUCAD_IOS_DEFAULT_FAMILY"
KEY_TMP_DIR=""

# --- 5. Argumen ---------------------------------------------------------------
show_help() {
    sed -n '3p;5,48p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

need_value() {
    [ $# -ge 2 ] && [ -n "$2" ] || die "opsi $1 butuh nilai"
}

while [ $# -gt 0 ]; do
    case "$1" in
        publish|testflight|upload) ACTION="publish"; shift ;;
        ipa|package)               ACTION="ipa"; shift ;;
        archive|xcarchive)         ACTION="archive"; shift ;;
        doctor|preflight)          ACTION="doctor"; shift ;;
        version)                   ACTION="version"; shift ;;
        device|build)              ACTION="device"; shift ;;
        sim|simulator)             ACTION="sim"; shift ;;
        run-sim|launch)            ACTION="run-sim"; shift ;;
        check)                     ACTION="check"; shift ;;
        clean)                     ACTION="clean"; shift ;;
        install-deps|deps)         ACTION="install-deps"; shift ;;
        --bump)          need_value "$@"; BUMP_KIND="$2"; shift 2 ;;
        --build-number)  need_value "$@"; BUILD_NUMBER_OVERRIDE="$2"; shift 2 ;;
        --no-upload)     DO_UPLOAD=0; shift ;;
        --skip-validate) DO_VALIDATE=0; shift ;;
        --dry-run)       DRY_RUN=1; shift ;;
        --debug)         BUILD_MODE="debug"; shift ;;
        --sim-name)      need_value "$@"; CUSTOM_SIM_NAME="$2"; shift 2 ;;
        --iphone)        DEVICE_FAMILY_MODE="universal"; shift ;;
        --iphone-only)   DEVICE_FAMILY_MODE="iphone"; shift ;;
        --ipad-only)     DEVICE_FAMILY_MODE="ipad"; shift ;;
        --bundle-id)     need_value "$@"; APPLE_BUNDLE_ID="$2"; shift 2 ;;
        --team-id)       need_value "$@"; APPLE_TEAM_ID="$2"; shift 2 ;;
        --help|-h)       show_help; exit 0 ;;
        *) print_error "argumen tidak dikenal: $1"; show_help >&2; exit 2 ;;
    esac
done

case "$BUMP_KIND" in
    ""|patch|minor|major) ;;
    *) die "--bump harus patch, minor, atau major (bukan '$BUMP_KIND')" ;;
esac

# --- 6. Identitas aplikasi ----------------------------------------------------
pbx_setting() {
    # Nilai pertama build setting $1 milik target iOS (SDKROOT = iphoneos).
    awk -v key="$1" '
        /buildSettings = \{/ { inblk = 1; val = ""; ios = 0; next }
        inblk && /^[[:space:]]*\};/ {
            if (ios && val != "" && !done) { print val; done = 1 }
            inblk = 0; next
        }
        inblk && $1 == "SDKROOT" && $3 == "iphoneos;" { ios = 1 }
        inblk && $1 == key { v = $3; sub(/;$/, "", v); gsub(/"/, "", v); val = v }
    ' "$PBXPROJ" 2>/dev/null || true
}

is_placeholder() {
    case "$1" in
        ""|YOUR_TEAM_ID|developer@example.com|*YOUR_*) return 0 ;;
        *) return 1 ;;
    esac
}

if is_placeholder "$APPLE_TEAM_ID"; then APPLE_TEAM_ID="$(pbx_setting DEVELOPMENT_TEAM)"; fi
if is_placeholder "$APPLE_BUNDLE_ID"; then APPLE_BUNDLE_ID="$(pbx_setting PRODUCT_BUNDLE_IDENTIFIER)"; fi

auth_mode() {
    if [ -n "$APPLE_API_KEY_ID" ] && [ -n "$APPLE_API_ISSUER_ID" ] && [ -n "$APPLE_API_KEY_PATH" ]; then
        echo "api-key"
    elif ! is_placeholder "$APPLE_ID" && [ -n "$APPLE_PASSWORD" ]; then
        echo "apple-id"
    else
        echo "none"
    fi
}

# --- 7. Versi -----------------------------------------------------------------
read_version() {
    [ -f "$VERSION_FILE" ] || die "berkas VERSION tidak ditemukan di $VERSION_FILE"
    tr -d '[:space:]' < "$VERSION_FILE"
}

require_store_version() {
    # App Store hanya menerima tiga bilangan bulat dipisah titik.
    case "$1" in
        *[!0-9.]*|.*|*.|*..*) die "VERSION '$1' bukan X.Y.Z numerik; App Store menolak sufiks pra-rilis" ;;
    esac
    local dots="${1//[^.]/}"
    [ "${#dots}" -eq 2 ] || die "VERSION '$1' harus berbentuk X.Y.Z"
}

bumped_version() {
    local maj min pat
    IFS=. read -r maj min pat <<EOF
$1
EOF
    case "$2" in
        major) maj=$((maj + 1)); min=0; pat=0 ;;
        minor) min=$((min + 1)); pat=0 ;;
        patch) pat=$((pat + 1)) ;;
    esac
    echo "$maj.$min.$pat"
}

write_version() {
    # Selaraskan setiap berkas yang menyimpan versi pemasaran. Build number
    # di pbxproj sengaja tidak disentuh: scripts/release-tag.sh menuntut
    # nilainya naik pada rilis desktop berikutnya.
    local new="$1"
    printf '%s\n' "$new" > "$VERSION_FILE"
    [ -f "$EDITOR_DIR/VERSION" ] && printf '%s\n' "$new" > "$EDITOR_DIR/VERSION"

    NEW_VERSION="$new" perl -0pi -e '
        s/(\[workspace\.package\](?:(?!\n\[).)*?\nversion\s*=\s*")[^"]+(")/$1$ENV{NEW_VERSION}$2/s
            or die "version [workspace.package] tidak ditemukan\n"' "$EDITOR_DIR/Cargo.toml"
    NEW_VERSION="$new" perl -0pi -e '
        s/(\[package\.metadata\.bundle\](?:(?!\n\[).)*?\nversion\s*=\s*")[^"]+(")/$1$ENV{NEW_VERSION}$2/s' \
        "$EDITOR_DIR/crates/$PKG_NAME/Cargo.toml"
    NEW_VERSION="$new" perl -pi -e \
        's/MARKETING_VERSION = [^;]*;/MARKETING_VERSION = $ENV{NEW_VERSION};/' "$PBXPROJ"
    if command -v cargo >/dev/null 2>&1; then
        (cd "$EDITOR_DIR" && cargo update --workspace --offline --quiet) ||
            print_warning "Cargo.lock tidak diperbarui; jalankan 'cargo update --workspace'"
    fi
}

last_build_number() {
    local from_file="" from_pbx="" last=0
    if [ -f "$BUILD_FILE" ]; then
        from_file="$(tr -d '[:space:]' < "$BUILD_FILE")"
        case "$from_file" in
            ""|*[!0-9]*) die "isi $BUILD_FILE bukan bilangan bulat: '$from_file'" ;;
        esac
        last="$from_file"
    fi
    # Benih bila pencacah belum ada: build number di proyek Xcode.
    [ -n "$from_file" ] && { echo "$last"; return 0; }
    from_pbx="$(sed -n 's/.*CURRENT_PROJECT_VERSION = \([0-9][0-9]*\);.*/\1/p' "$PBXPROJ" 2>/dev/null | sort -n | tail -1)"
    if [ -n "$from_pbx" ] && [ "$from_pbx" -gt "$last" ]; then
        last="$from_pbx"
    fi
    echo "$last"
}

resolve_versions() {
    VERSION="$(read_version)"
    require_store_version "$VERSION"
    NEW_VERSION_PENDING=""
    if [ -n "$BUMP_KIND" ]; then
        NEW_VERSION_PENDING="$(bumped_version "$VERSION" "$BUMP_KIND")"
        VERSION="$NEW_VERSION_PENDING"
    fi
    LAST_BUILD="$(last_build_number)"
    if [ -n "$BUILD_NUMBER_OVERRIDE" ]; then
        case "$BUILD_NUMBER_OVERRIDE" in
            *[!0-9]*) die "--build-number harus bilangan bulat positif" ;;
        esac
        BUILD_NUMBER="$BUILD_NUMBER_OVERRIDE"
        if [ "$BUILD_NUMBER" -le "$LAST_BUILD" ]; then
            print_warning "build number $BUILD_NUMBER <= yang terakhir dipakai ($LAST_BUILD); App Store Connect menolak duplikat"
        fi
    else
        BUILD_NUMBER=$((LAST_BUILD + 1))
    fi
}

commit_versions() {
    # Ditulis SEBELUM membangun: nomor yang sudah dipesan tidak pernah dipakai
    # ulang walau unggahan gagal di tengah jalan.
    if [ -n "$NEW_VERSION_PENDING" ]; then
        write_version "$NEW_VERSION_PENDING"
        print_success "versi pemasaran dinaikkan ke $NEW_VERSION_PENDING"
    fi
    mkdir -p "$(dirname "$BUILD_FILE")"
    printf '%s\n' "$BUILD_NUMBER" > "$BUILD_FILE"
}

# --- 8. Prasyarat -------------------------------------------------------------
PREFLIGHT_FAILED=0
fail_check() { print_error "$1"; PREFLIGHT_FAILED=1; }

check_toolchain() {
    [ "$(uname -s)" = "Darwin" ] || fail_check "hanya berjalan di macOS"

    if ! xcodebuild -version >/dev/null 2>&1; then
        fail_check "Xcode tidak aktif ($(xcode-select -p 2>/dev/null || echo 'tanpa developer dir')). Pasang Xcode lalu: sudo xcode-select -s /Applications/Xcode.app"
    elif ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
        fail_check "SDK iphoneos tidak ditemukan; buka Xcode > Settings > Components dan pasang platform iOS"
    else
        print_status "$(xcodebuild -version 2>/dev/null | tr '\n' ' ')· iOS SDK $(xcrun --sdk iphoneos --show-sdk-version 2>/dev/null)"
    fi

    if ! command -v cargo >/dev/null 2>&1; then
        fail_check "cargo tidak ditemukan di PATH"
    elif command -v rustup >/dev/null 2>&1 &&
        ! grep -qx "$IOS_ARM_TARGET" <<<"$(rustup target list --installed 2>/dev/null || true)"; then
        if [ "$DRY_RUN" = 1 ] || [ "$ACTION" = "doctor" ]; then
            fail_check "target Rust $IOS_ARM_TARGET belum terpasang (./build_ipad.sh install-deps)"
        else
            print_status "memasang target Rust $IOS_ARM_TARGET..."
            rustup target add "$IOS_ARM_TARGET" || fail_check "gagal memasang target $IOS_ARM_TARGET"
        fi
    fi

    [ -f "$PBXPROJ" ] || fail_check "$XCODEPROJ tidak ditemukan (make xcode-project)"
}

check_identity() {
    [ -n "$ENV_FILE" ] || print_warning ".env tidak ditemukan di $ROOT_DIR; salin .env.example ke .env"
    [ -n "$APPLE_TEAM_ID" ] || fail_check "APPLE_TEAM_ID kosong (.env)"
    [ -n "$APPLE_BUNDLE_ID" ] || fail_check "APPLE_BUNDLE_ID kosong (.env)"

    case "$(auth_mode)" in
        api-key)
            [ -f "$APPLE_API_KEY_PATH" ] || fail_check "APPLE_API_KEY_PATH tidak menunjuk berkas .p8: $APPLE_API_KEY_PATH"
            print_status "autentikasi: kunci API App Store Connect ($APPLE_API_KEY_ID)"
            ;;
        apple-id)
            print_status "autentikasi: Apple ID + app-specific password"
            print_warning "tanda tangan otomatis tanpa kunci API butuh akun yang sudah masuk di Xcode > Settings > Accounts"
            ;;
        none)
            if [ "$ACTION" = "publish" ] && [ "$DO_UPLOAD" = 1 ]; then
                fail_check "kredensial unggah kosong: isi APPLE_API_KEY_ID + APPLE_API_ISSUER_ID + APPLE_API_KEY_PATH, atau APPLE_ID + APPLE_PASSWORD di .env"
            else
                print_warning "tanpa kredensial di .env: tanda tangan memakai akun yang masuk di Xcode"
            fi
            ;;
    esac
}

preflight() {
    check_toolchain
    check_identity
    if [ "$PREFLIGHT_FAILED" = 1 ]; then
        [ "$DRY_RUN" = 1 ] && { print_warning "prasyarat belum lengkap (dry-run diteruskan)"; return 0; }
        die "prasyarat belum terpenuhi; perbaiki butir di atas lalu jalankan ulang"
    fi
    print_success "prasyarat lengkap"
}

# --- 9. Jalur rilis: xcodebuild ----------------------------------------------
run_logged() {
    # run_logged <nama-log> <perintah...>: keluaran ke berkas, ekor log saat gagal.
    local name="$1"; shift
    local log="$LOG_DIR/$name.log"
    mkdir -p "$LOG_DIR"
    print_status "$name → $log"
    if ! "$@" >"$log" 2>&1; then
        echo "----- 60 baris terakhir $log -----" >&2
        tail -n 60 "$log" >&2
        die "$name gagal; log lengkap: $log"
    fi
}

xcode_auth_args() {
    # Diisi ke array global XC_AUTH (kosong bila tanpa kunci API).
    XC_AUTH=()
    if [ "$(auth_mode)" = "api-key" ]; then
        XC_AUTH=(-authenticationKeyPath "$APPLE_API_KEY_PATH"
                 -authenticationKeyID "$APPLE_API_KEY_ID"
                 -authenticationKeyIssuerID "$APPLE_API_ISSUER_ID")
    fi
}

do_archive() {
    xcode_auth_args
    rm -rf "$ARCHIVE_PATH"
    mkdir -p "$WORK_DIR"
    run_logged archive xcodebuild archive \
        -project "$XCODEPROJ" \
        -scheme "$SCHEME" \
        -configuration Release \
        -destination "generic/platform=iOS" \
        -archivePath "$ARCHIVE_PATH" \
        -derivedDataPath "$WORK_DIR/DerivedData" \
        -allowProvisioningUpdates \
        ${XC_AUTH[@]+"${XC_AUTH[@]}"} \
        MARKETING_VERSION="$VERSION" \
        CURRENT_PROJECT_VERSION="$BUILD_NUMBER" \
        DEVELOPMENT_TEAM="$APPLE_TEAM_ID" \
        PRODUCT_BUNDLE_IDENTIFIER="$APPLE_BUNDLE_ID" \
        TARGETED_DEVICE_FAMILY="$(device_family | tr ' ' ',')"
    verify_archive
    print_success "arsip: $ARCHIVE_PATH"
}

plist_get() { /usr/libexec/PlistBuddy -c "Print :$2" "$1" 2>/dev/null || true; }

device_family() {
    case "$DEVICE_FAMILY_MODE" in
        universal) echo "1 2" ;;
        ipad)      echo "2" ;;
        iphone)    echo "1" ;;
        *)         pbx_setting TARGETED_DEVICE_FAMILY | tr ',' ' ' ;;
    esac
}

verify_archive() {
    # Gagal di sini jauh lebih murah daripada ditolak App Store Connect
    # sepuluh menit kemudian.
    local app
    app="$(find "$ARCHIVE_PATH/Products/Applications" -maxdepth 1 -name '*.app' 2>/dev/null | head -n1)"
    [ -n "$app" ] || die "arsip tidak berisi .app: $ARCHIVE_PATH"
    local plist="$app/Info.plist"

    local got
    got="$(plist_get "$plist" CFBundleShortVersionString)"
    [ "$got" = "$VERSION" ] || die "CFBundleShortVersionString arsip '$got' != '$VERSION'"
    got="$(plist_get "$plist" CFBundleVersion)"
    [ "$got" = "$BUILD_NUMBER" ] || die "CFBundleVersion arsip '$got' != '$BUILD_NUMBER'"
    got="$(plist_get "$plist" CFBundleIdentifier)"
    [ "$got" = "$APPLE_BUNDLE_ID" ] || die "CFBundleIdentifier arsip '$got' != '$APPLE_BUNDLE_ID'"

    local exe
    exe="$app/$(plist_get "$plist" CFBundleExecutable)"
    [ -f "$exe" ] || die "executable tidak ada di arsip: $exe"
    case " $(lipo -archs "$exe" 2>/dev/null) " in
        *" arm64 "*) ;;
        *) die "executable bukan arm64: $exe" ;;
    esac

    [ -f "$app/PrivacyInfo.xcprivacy" ] || die "PrivacyInfo.xcprivacy tidak ada di arsip"
    got="$(plist_get "$plist" UIDeviceFamily | tr -dc '0-9 ' | xargs)"
    [ "$got" = "$(device_family)" ] || die "UIDeviceFamily arsip '$got' != '$(device_family)' (TARGETED_DEVICE_FAMILY di pbxproj)"
    [ -f "$app/Assets.car" ] || die "Assets.car tidak ada: ikon aplikasi tidak terkompilasi (make xcode-assets)"
    [ -n "$(plist_get "$plist" UILaunchStoryboardName)" ] ||
        print_warning "UILaunchStoryboardName kosong: iPadOS menjalankan aplikasi dalam mode kompatibilitas"

    codesign --verify --strict --deep "$app" 2>/dev/null ||
        die "tanda tangan arsip tidak valid: codesign --verify --strict --deep '$app'"
    local codesign_info
    codesign_info="$(codesign -dv "$app" 2>&1 || true)"
    grep -Fq "TeamIdentifier=$APPLE_TEAM_ID" <<<"$codesign_info" ||
        die "arsip tidak ditandatangani oleh tim $APPLE_TEAM_ID (ad-hoc?)"
}

do_export() {
    xcode_auth_args
    local options="$WORK_DIR/ExportOptions.plist"
    cat > "$options" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>method</key>
    <string>app-store-connect</string>
    <key>destination</key>
    <string>export</string>
    <key>signingStyle</key>
    <string>automatic</string>
    <key>teamID</key>
    <string>$APPLE_TEAM_ID</string>
    <key>uploadSymbols</key>
    <true/>
    <key>manageAppVersionAndBuildNumber</key>
    <false/>
</dict>
</plist>
EOF
    rm -rf "$EXPORT_DIR"
    run_logged export xcodebuild -exportArchive \
        -archivePath "$ARCHIVE_PATH" \
        -exportOptionsPlist "$options" \
        -exportPath "$EXPORT_DIR" \
        -allowProvisioningUpdates \
        ${XC_AUTH[@]+"${XC_AUTH[@]}"}

    IPA_PATH="$(find "$EXPORT_DIR" -maxdepth 1 -name '*.ipa' | head -n1)"
    [ -n "$IPA_PATH" ] || die "ekspor tidak menghasilkan .ipa (lihat $LOG_DIR/export.log)"

    mkdir -p "$DIST_IOS_DIR"
    DIST_IPA="$DIST_IOS_DIR/$APP_NAME-$VERSION-$BUILD_NUMBER.ipa"
    cp -f "$IPA_PATH" "$DIST_IPA"
    print_success "ipa: $DIST_IPA ($(du -h "$IPA_PATH" | cut -f1))"
}

altool_auth_args() {
    # Diisi ke array global AL_AUTH. Rahasia tidak pernah masuk argv:
    # sandi lewat @env:, kunci API lewat berkas.
    AL_AUTH=()
    case "$(auth_mode)" in
        api-key)
            # altool mencari AuthKey_<ID>.p8 di API_PRIVATE_KEYS_DIR.
            local expected="AuthKey_$APPLE_API_KEY_ID.p8"
            if [ "$(basename "$APPLE_API_KEY_PATH")" = "$expected" ]; then
                API_PRIVATE_KEYS_DIR="$(cd "$(dirname "$APPLE_API_KEY_PATH")" && pwd)"
            else
                KEY_TMP_DIR="$(mktemp -d)"
                chmod 700 "$KEY_TMP_DIR"
                cp "$APPLE_API_KEY_PATH" "$KEY_TMP_DIR/$expected"
                chmod 600 "$KEY_TMP_DIR/$expected"
                API_PRIVATE_KEYS_DIR="$KEY_TMP_DIR"
            fi
            export API_PRIVATE_KEYS_DIR
            AL_AUTH=(--apiKey "$APPLE_API_KEY_ID" --apiIssuer "$APPLE_API_ISSUER_ID")
            ;;
        apple-id)
            export APPLE_PASSWORD
            AL_AUTH=(-u "$APPLE_ID" -p "@env:APPLE_PASSWORD")
            if [ -n "$APPLE_PROVIDER_PUBLIC_ID" ]; then
                AL_AUTH+=(--provider-public-id "$APPLE_PROVIDER_PUBLIC_ID")
            fi
            ;;
    esac
}

cleanup() {
    if [ -n "$KEY_TMP_DIR" ] && [ -d "$KEY_TMP_DIR" ]; then
        rm -rf "$KEY_TMP_DIR"
    fi
}
trap cleanup EXIT

do_upload() {
    [ "$(auth_mode)" != "none" ] || die "tidak ada kredensial unggah di .env"
    xcrun --find altool >/dev/null 2>&1 ||
        die "altool tidak ada di Xcode ini; unggah $IPA_PATH lewat Transporter.app, atau ganti jalur unggah ke 'xcodebuild -exportArchive' dengan destination=upload (docs/PLAN_IPAD.md)"
    altool_auth_args

    if [ "$DO_VALIDATE" = 1 ]; then
        run_logged validate xcrun altool --validate-app -f "$IPA_PATH" -t ios "${AL_AUTH[@]}"
        print_success "validasi App Store Connect lulus"
    fi
    run_logged upload xcrun altool --upload-app -f "$IPA_PATH" -t ios "${AL_AUTH[@]}"
    print_success "terunggah: $APP_NAME $VERSION ($BUILD_NUMBER) → App Store Connect"
}

print_plan() {
    echo "  aksi          : $ACTION$([ "$DRY_RUN" = 1 ] && echo ' (dry-run)')" >&2
    echo "  versi         : $VERSION$([ -n "$NEW_VERSION_PENDING" ] && echo " (dinaikkan: $BUMP_KIND)")" >&2
    echo "  build number  : $BUILD_NUMBER (terakhir: $LAST_BUILD)" >&2
    echo "  bundle id     : ${APPLE_BUNDLE_ID:-<kosong>}" >&2
    echo "  perangkat     : $(device_family | sed 's/1/iPhone/; s/2/iPad/; s/ / + /')" >&2
    echo "  team id       : ${APPLE_TEAM_ID:-<kosong>}" >&2
    echo "  autentikasi   : $(auth_mode)" >&2
    echo "  .env          : ${ENV_FILE:-<tidak ada>}" >&2
    echo "  folder kerja  : $WORK_DIR" >&2
}

do_release() {
    # $1 = tahap terakhir: archive | ipa | publish
    local last_stage="$1"
    resolve_versions
    print_plan
    case " $(device_family) " in
        *" 1 "*)
            print_warning "build ini memuat iPhone. Untuk TestFlight internal saja: sekali dirilis di App Store, dukungan iPhone tidak bisa dicabut"
            ;;
    esac
    preflight
    if [ "$DRY_RUN" = 1 ]; then
        print_status "dry-run: tidak ada berkas yang ditulis, tidak ada yang dibangun"
        return 0
    fi
    commit_versions

    do_archive
    [ "$last_stage" = "archive" ] && return 0
    do_export
    if [ "$last_stage" = "publish" ] && [ "$DO_UPLOAD" = 1 ]; then
        do_upload
        echo "" >&2
        print_status "Build muncul di TestFlight setelah diproses Apple (biasanya 5–30 menit)."
    fi
    print_status "Commit build number yang baru: git add apple/ios/BUILD_NUMBER$([ -n "$NEW_VERSION_PENDING" ] && echo ' ../VERSION VERSION Cargo.toml Cargo.lock crates/ducad-app/Cargo.toml DUCAD.xcodeproj')"
}

# --- 10. Jalur pengembangan: bundle rakitan tangan ---------------------------
# Hanya untuk simulator dan uji cepat di perangkat. Tidak memuat Assets.car
# maupun LaunchScreen terkompilasi, jadi TIDAK boleh diunggah ke App Store.

cargo_ios() {
    # Variabel Xcode yang menunjuk SDK iOS merusak kompilasi proc-macro host.
    unset SDKROOT CFLAGS CXXFLAGS LDFLAGS CC CXX
    cargo "$@"
}

dev_bundle() {
    local target="$1" is_sim="$2"
    local subdir="release" flag="--release"
    if [ "$BUILD_MODE" = "debug" ]; then subdir="debug"; flag=""; fi
    local app="$DIST_IOS_DIR/$APP_NAME.app"
    [ "$is_sim" = "true" ] && app="$DIST_IOS_DIR/$APP_NAME-Simulator.app"

    VERSION="$(read_version)"
    local build="${BUILD_NUMBER_OVERRIDE:-$(last_build_number)}"

    print_status "cargo build $PKG_NAME → $target ($BUILD_MODE)"
    # shellcheck disable=SC2086
    cargo_ios build $flag -p "$PKG_NAME" --target "$target"
    local bin="$EDITOR_DIR/target/$target/$subdir/$BIN_NAME"
    [ -f "$bin" ] || die "binary tidak ditemukan: $bin"

    rm -rf "$app"
    mkdir -p "$app"
    cp "$bin" "$app/$BIN_NAME"
    chmod +x "$app/$BIN_NAME"

    # Plist yang sama dengan proyek Xcode; variabel $(...) dan kunci yang
    # biasanya disisipkan Xcode diisi di sini.
    sed -e 's/\$(DEVELOPMENT_LANGUAGE)/id/' -e "s/\$(EXECUTABLE_NAME)/$BIN_NAME/" \
        -e "s/\$(PRODUCT_BUNDLE_IDENTIFIER)/$APPLE_BUNDLE_ID/" -e "s/\$(PRODUCT_NAME)/DUCAD/" \
        -e 's/\$(PRODUCT_BUNDLE_PACKAGE_TYPE)/APPL/' -e "s/\$(MARKETING_VERSION)/$VERSION/" \
        -e "s/\$(CURRENT_PROJECT_VERSION)/$build/" "$PLIST_SOURCE" > "$app/Info.plist"
    if grep -q '\$(' "$app/Info.plist"; then die "variabel Xcode belum terisi di $app/Info.plist"; fi
    local platform="iPhoneOS" family
    [ "$is_sim" = "true" ] && platform="iPhoneSimulator"
    plutil -insert MinimumOSVersion -string "$(pbx_setting IPHONEOS_DEPLOYMENT_TARGET)" "$app/Info.plist"
    plutil -insert CFBundleSupportedPlatforms -json "[\"$platform\"]" "$app/Info.plist"
    family="$(device_family | tr ' ' ',')"
    plutil -insert UIDeviceFamily -json "[$family]" "$app/Info.plist"
    cp "$EDITOR_DIR/apple/ios/PrivacyInfo.xcprivacy" "$app/"
    xcrun ibtool --compile "$app/LaunchScreen.storyboardc" \
        "$EDITOR_DIR/apple/ios/Base.lproj/LaunchScreen.storyboard" >/dev/null 2>&1 ||
        print_warning "LaunchScreen tidak terkompilasi; layar simulator bisa tampil letterbox"

    local icon="$EDITOR_DIR/assets/icon_ipad.png"
    [ -f "$icon" ] || icon="$EDITOR_DIR/assets/icon.png"
    if [ -f "$icon" ]; then
        sips -z 152 152 "$icon" --out "$app/AppIcon76x76@2x.png" >/dev/null 2>&1 || true
        sips -z 167 167 "$icon" --out "$app/AppIcon83.5x83.5@2x.png" >/dev/null 2>&1 || true
    fi

    xattr -cr "$app" 2>/dev/null || true
    find "$app" \( -name '.DS_Store' -o -name '._*' \) -delete 2>/dev/null || true

    local identity="-"
    if [ "$is_sim" != "true" ]; then
        identity="$(security find-identity -v -p codesigning 2>/dev/null |
            sed -n 's/.*"\(Apple Development[^"]*\)".*/\1/p' | head -n1)"
        [ -n "$identity" ] || die "tidak ada sertifikat 'Apple Development' di keychain; pakai Xcode (skema $SCHEME) untuk memasang ke iPad"
    fi
    codesign --force --sign "$identity" --timestamp=none "$app" ||
        die "codesign gagal untuk $app"
    print_success "bundle pengembangan: $app"
}

do_run_sim() {
    command -v xcrun >/dev/null 2>&1 || die "xcrun tidak ditemukan"
    dev_bundle "$IOS_SIM_TARGET" "true"
    local app="$DIST_IOS_DIR/$APP_NAME-Simulator.app"
    local kind="iPad"
    case "$DEVICE_FAMILY_MODE" in
        universal|iphone) kind="iPhone" ;;
    esac
    local id="" uuid_re='[A-F0-9-]\{36\}'

    if [ -n "$CUSTOM_SIM_NAME" ]; then
        id="$(xcrun simctl list devices available | grep -F "$CUSTOM_SIM_NAME" | head -n1 | grep -o "$uuid_re" | head -n1 || true)"
        [ -n "$id" ] || die "simulator '$CUSTOM_SIM_NAME' tidak ditemukan"
    fi
    [ -n "$id" ] || id="$(xcrun simctl list devices | grep -i "$kind" | grep 'Booted' | head -n1 | grep -o "$uuid_re" | head -n1 || true)"
    [ -n "$id" ] || id="$(xcrun simctl list devices available | grep -i "$kind" | head -n1 | grep -o "$uuid_re" | head -n1 || true)"
    [ -n "$id" ] || die "tidak ada simulator $kind; pasang lewat Xcode > Settings > Components"

    xcrun simctl boot "$id" 2>/dev/null || true
    open -a Simulator 2>/dev/null || true
    xcrun simctl install "$id" "$app"
    xcrun simctl launch "$id" "$APPLE_BUNDLE_ID"
    print_success "DUCAD berjalan di simulator $id"
}

do_clean() {
    rm -rf "$DIST_IOS_DIR" "$WORK_DIR" \
        "$EDITOR_DIR/target/$IOS_ARM_TARGET" "$EDITOR_DIR/target/$IOS_SIM_TARGET"
    print_success "artefak iOS dibersihkan"
}

# --- 11. Dispatcher -----------------------------------------------------------
printf '%b%bDUCAD %s — %s%b\n' "$CYAN" "$BOLD" "$DUCAD_IOS_LABEL" "$ACTION" "$NC" >&2

case "$ACTION" in
    publish) do_release publish ;;
    ipa)     DO_UPLOAD=0; do_release ipa ;;
    archive) do_release archive ;;
    doctor)
        resolve_versions
        print_plan
        check_toolchain
        check_identity
        [ "$PREFLIGHT_FAILED" = 0 ] || exit 1
        print_success "siap membangun dan mengunggah"
        ;;
    version)
        resolve_versions
        echo "$VERSION ($BUILD_NUMBER)"
        ;;
    device)  dev_bundle "$IOS_ARM_TARGET" "false" ;;
    sim)     dev_bundle "$IOS_SIM_TARGET" "true" ;;
    run-sim) do_run_sim ;;
    check)   cargo_ios check --target "$IOS_ARM_TARGET" -p "$PKG_NAME" ;;
    clean)   do_clean ;;
    install-deps)
        rustup target add "$IOS_ARM_TARGET" "$IOS_SIM_TARGET"
        print_success "target Rust iOS terpasang"
        ;;
esac
