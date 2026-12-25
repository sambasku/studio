#!/usr/bin/env bash
# Build the app for the system this runs on and pack it into dist/.
#   macOS    a zip with SambasKu Studio.app, for Apple Silicon and Intel
#   Windows  a zip with SambasKu Studio.exe
#   Linux    a tar.gz with the program and install.sh, which puts it into the menu
set -e
cd "$(dirname "$0")/.."
export STUDIO_RELEASE=1
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name="SambasKu-Studio-$version"
rm -rf dist && mkdir dist
case "$(uname -s)" in
  Darwin)
    ./build-app.sh "dist/SambasKu Studio.app"
    ditto -c -k --keepParent "dist/SambasKu Studio.app" "dist/$name-macos.zip"
    rm -r "dist/SambasKu Studio.app"
    ;;
  Linux)
    cargo build --release --locked
    to="dist/$name-linux-$(uname -m)"
    mkdir "$to"
    cp target/release/sambasku-studio packaging/install.sh packaging/sambasku-studio.desktop "$to"
    cp assets/icon.png "$to/sambasku-studio.png"
    tar -C dist -czf "$to.tar.gz" "$(basename "$to")"
    rm -r "$to"
    ;;
  *)
    cargo build --release --locked
    cp target/release/sambasku-studio.exe "dist/SambasKu Studio.exe"
    (cd dist && 7z a -bso0 "$name-windows-x86_64.zip" "SambasKu Studio.exe" && rm "SambasKu Studio.exe")
    ;;
esac
ls -l dist
