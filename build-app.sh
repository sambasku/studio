#!/bin/sh
# Build "SambasKu Studio.app" from source, next to this script. It finds content_video by looking upwards,
# so keep the app inside this folder (an alias or the Dock may point to it).
set -e
cd "$(dirname "$0")"
PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=12.0
cargo build --release --locked
program=${CARGO_TARGET_DIR:-target}/release/sambasku-studio
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=${1:-SambasKu Studio.app}
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
cp "$program" "$contents/MacOS/sambasku-studio.new"
mv -f "$contents/MacOS/sambasku-studio.new" "$contents/MacOS/sambasku-studio"   # safe while the app is open
cp assets/icon.icns "$contents/Resources/icon.icns"
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>SambasKu Studio</string>
<key>CFBundleIdentifier</key><string>com.sambasku.studio</string>
<key>CFBundleExecutable</key><string>sambasku-studio</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleDevelopmentRegion</key><string>id</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.video</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSDesktopFolderUsageDescription</key><string>Untuk menyalin gambar dan suara yang kamu pilih ke folder episode.</string>
<key>NSDocumentsFolderUsageDescription</key><string>Untuk menyalin gambar dan suara yang kamu pilih ke folder episode.</string>
<key>NSDownloadsFolderUsageDescription</key><string>Untuk menyalin gambar dan suara yang kamu pilih ke folder episode.</string>
</dict></plist>
PLIST
codesign --force --sign - "$app"
echo "Done: $(cd "$(dirname "$app")" && pwd)/$(basename "$app")"
