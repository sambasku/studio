#!/usr/bin/env bash
# What building and testing needs on a GitHub runner.
set -e
case "$(uname -s)" in
  Darwin) command -v ffmpeg > /dev/null || brew install --quiet ffmpeg ;;
  Linux)
    sudo apt-get update -qq
    sudo apt-get install -qq -y ffmpeg libasound2-dev libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libxcb1-dev \
      libssl-dev libzstd-dev libvulkan1 mesa-vulkan-drivers xvfb x11-apps imagemagick xdotool openbox fonts-ubuntu > /dev/null
    ;;
  *) command -v ffmpeg > /dev/null || choco install ffmpeg -y --no-progress > /dev/null ;;
esac
ffmpeg -version | head -1
git config --global user.name > /dev/null || git config --global user.name Runner
git config --global user.email > /dev/null || git config --global user.email runner@example.com
