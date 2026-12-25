#!/bin/sh
# Put SambasKu Studio into the menu of this user. "./install.sh remove" takes it out again; settings and logs stay.
set -e
cd "$(dirname "$0")"
bin="$HOME/.local/bin"
share="${XDG_DATA_HOME:-$HOME/.local/share}"
if [ "$1" = remove ]; then
  rm -f "$bin/sambasku-studio" "$share/applications/com.sambasku.studio.desktop" "$share/icons/hicolor/256x256/apps/sambasku-studio.png"
  echo "Removed."
  exit
fi
mkdir -p "$bin" "$share/applications" "$share/icons/hicolor/256x256/apps"
install -m 755 sambasku-studio "$bin/sambasku-studio"
install -m 644 sambasku-studio.png "$share/icons/hicolor/256x256/apps/sambasku-studio.png"
sed "s|^Exec=.*|Exec=\"$bin/sambasku-studio\"|" sambasku-studio.desktop > "$share/applications/com.sambasku.studio.desktop"
echo "Installed. Open SambasKu Studio from the menu, or run $bin/sambasku-studio"
