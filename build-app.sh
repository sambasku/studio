#!/bin/bash
# Build "SambasKu Studio Dev.app" from source, next to this script. It has its own name, icon, settings and log, so it
# can be open next to the release people download. With STUDIO_RELEASE=1 this makes that release.
set -e
cd "$(dirname "$0")"
PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=12.0
target=${CARGO_TARGET_DIR:-target}
if [ -n "$STUDIO_RELEASE" ]; then
  # one app for Apple Silicon and Intel
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin
  program=$target/sambasku-studio-both
  lipo -create -output "$program" "$target"/{aarch64,x86_64}-apple-darwin/release/sambasku-studio
else
  cargo build --release --locked
  program=$target/release/sambasku-studio
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ -n "$STUDIO_RELEASE" ]; then
  name="SambasKu Studio" id=com.sambasku.studio icon=icon
else
  name="SambasKu Studio Dev" id=com.sambasku.studio.dev icon=icon-dev
fi
app=${1:-$name.app}
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
cp "$program" "$contents/MacOS/sambasku-studio.new"
mv -f "$contents/MacOS/sambasku-studio.new" "$contents/MacOS/sambasku-studio"   # safe while the app is open
cp "assets/$icon.icns" "$contents/Resources/icon.icns"
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$name</string>
<key>CFBundleIdentifier</key><string>$id</string>
<key>CFBundleExecutable</key><string>sambasku-studio</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.video</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSDesktopFolderUsageDescription</key><string>To copy the images and audio you choose into the episode.</string>
<key>NSDocumentsFolderUsageDescription</key><string>To copy the images and audio you choose into the episode.</string>
<key>NSDownloadsFolderUsageDescription</key><string>To copy the images and audio you choose into the episode.</string>
</dict></plist>
PLIST
codesign --force --sign - "$app"
echo "Done: $(cd "$(dirname "$app")" && pwd)/$(basename "$app")"
