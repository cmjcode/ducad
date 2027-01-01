#!/bin/bash
# ==============================================================================
# DUCAD Xcode Archive & App Store Connect Publisher (CLI Helper)
# ==============================================================================
# Usage:
#   ./apple/scripts/publish_xcode.sh macos [archive|upload]
# iPad: ./build_ipad.sh archive | publish
# ==============================================================================

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APPLE_DIR="$(dirname "$SCRIPT_DIR")"
EDITOR_DIR="$(dirname "$APPLE_DIR")"
ROOT_DIR="$(dirname "$EDITOR_DIR")"

# Load .env credentials if available
if [ -f "$ROOT_DIR/.env" ]; then
    set -a; source "$ROOT_DIR/.env"; set +a
elif [ -f "$EDITOR_DIR/.env" ]; then
    set -a; source "$EDITOR_DIR/.env"; set +a
fi

cd "$EDITOR_DIR"

PROJECT_FILE="DUCAD.xcodeproj"
DIST_DIR="$EDITOR_DIR/dist/xcode"
mkdir -p "$DIST_DIR"

PLATFORM="${1:-macos}"
ACTION="${2:-upload}"

show_help() {
    echo "Usage: $0 [macos] [archive|upload]"
    echo ""
    echo "Actions:"
    echo "  archive  - Build .xcarchive only (ready for Xcode Organizer)"
    echo "  upload   - Build .xcarchive, export .pkg, and upload to App Store Connect"
    echo ""
}

if [ "$1" = "--help" ] || [ "$1" = "-h" ]; then
    show_help
    exit 0
fi

archive_macos() {
    echo "💻 [Xcode Build] Archiving DUCAD-macOS..."
    local archive_path="$DIST_DIR/DUCAD-macOS.xcarchive"
    rm -rf "$archive_path"
    
    xcodebuild archive \
        -project "$PROJECT_FILE" \
        -scheme "DUCAD-macOS" \
        -destination "generic/platform=macOS" \
        -archivePath "$archive_path" \
        -configuration Release
        
    echo "✅ macOS Archive created at: $archive_path"
}

upload_macos() {
    archive_macos
    local archive_path="$DIST_DIR/DUCAD-macOS.xcarchive"
    local pkg_dir="$DIST_DIR/macos-export"
    mkdir -p "$pkg_dir"
    
    cat << EOF > "$DIST_DIR/ExportOptions-macOS.plist"
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>method</key>
    <string>app-store-connect</string>
    <key>uploadSymbols</key>
    <true/>
</dict>
</plist>
EOF

    echo "📤 Exporting & Uploading macOS PKG via xcodebuild..."
    xcodebuild -exportArchive \
        -archivePath "$archive_path" \
        -exportOptionsPlist "$DIST_DIR/ExportOptions-macOS.plist" \
        -exportPath "$pkg_dir" \
        -allowProvisioningUpdates || {
            echo "⚠️ Archive is ready in Organizer: $archive_path"
            echo "ℹ️  You can open Xcode -> Window -> Organizer -> Distribute App to upload with 1 click."
        }
}

case "$PLATFORM" in
    macos)
        if [ "$ACTION" = "archive" ]; then
            archive_macos
        else
            upload_macos
        fi
        ;;
    *)
        echo "Unknown platform: $PLATFORM"
        show_help
        exit 1
        ;;
esac

echo ""
echo "🎉 Process complete! Archives and exports stored in $DIST_DIR"
