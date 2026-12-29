#!/usr/bin/env bash
# Siapkan tanda tangan pembaruan DUCAD (Minisign) — dijalankan SEKALI oleh
# pemilik rilis, di mesinnya sendiri. Skrip ini tidak pernah mengirim kunci
# rahasia ke mana pun kecuali Anda menjawab "y" untuk memasangnya sebagai
# GitHub Actions secret lewat `gh`.
#
# Hasil:
#   - ~/.minisign/ducad-update.key  (kunci rahasia, terenkripsi kata sandi)
#   - ~/.minisign/ducad-update.pub  (kunci publik)
#   - (opsional) secret DUCAD_UPDATE_MINISIGN_SECKEY / _PASS dan variable
#     DUCAD_UPDATE_PUBKEY di repo GitHub.
#
# Setelah variable DUCAD_UPDATE_PUBKEY terisi, setiap build rilis menanam
# kunci publik itu (`ducad-update::DEFAULT_UPDATE_PUBKEY`) dan aplikasi
# menolak pembaruan yang manifest `.sha256`-nya tidak bertanda tangan.
# Simpan cadangan kunci rahasia + kata sandinya di pengelola sandi: bila
# hilang, pengguna lama tidak bisa menerima pembaruan otomatis lagi.
set -euo pipefail

KEY_DIR="${KEY_DIR:-$HOME/.minisign}"
SEC="$KEY_DIR/ducad-update.key"
PUB="$KEY_DIR/ducad-update.pub"

command -v minisign >/dev/null || { echo "Pasang minisign dulu (brew install minisign / apt install minisign)"; exit 1; }

if [ -e "$SEC" ]; then
    echo "Kunci sudah ada di $SEC — tidak ditimpa."
else
    mkdir -p "$KEY_DIR" && chmod 700 "$KEY_DIR"
    minisign -G -s "$SEC" -p "$PUB"
    chmod 600 "$SEC"
fi

PUBKEY="$(sed -n 2p "$PUB")"
echo
echo "Kunci publik: $PUBKEY"
echo "Tambahkan ke .env lokal (untuk build_macos.sh):"
echo "  DUCAD_UPDATE_PUBKEY='$PUBKEY'"
echo "  DUCAD_UPDATE_MINISIGN_SECKEY_FILE='$SEC'"
echo

if command -v gh >/dev/null; then
    read -r -p "Pasang ke GitHub (secret kunci rahasia + kata sandi, variable kunci publik)? [y/N] " ans
    if [ "${ans:-N}" = "y" ]; then
        gh secret set DUCAD_UPDATE_MINISIGN_SECKEY < "$SEC"
        read -r -s -p "Kata sandi kunci (kosongkan bila dibuat tanpa sandi): " pass; echo
        printf '%s' "$pass" | gh secret set DUCAD_UPDATE_MINISIGN_PASS
        gh variable set DUCAD_UPDATE_PUBKEY --body "$PUBKEY"
        echo "Terpasang. Rilis berikutnya ditandatangani dan aplikasinya mewajibkan tanda tangan."
    fi
fi
