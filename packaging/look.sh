#!/usr/bin/env bash
# Open the release build on a made-up content folder and take pictures of its pages into look/, for a system we do not
# have here. Fails when the app does not stay open.
set -e
cd "$(dirname "$0")/.."
rm -rf look && mkdir look
work=$(mktemp -d)
packaging/sample.sh "$work/content"
echo '{"sounds": true}' > "$work/settings.json"
windows=; [ "$(uname -s)" = Linux ] || windows=1
path() { if [ $windows ]; then cygpath -w "$1"; else echo "$1"; fi; }
SAMBASKU_ROOT=$(path "$work/content"); SAMBASKU_SETTINGS=$(path "$work/settings.json")
export SAMBASKU_ROOT SAMBASKU_SETTINGS
if [ ! $windows ]; then
  Xvfb :7 -screen 0 1280x860x24 > /dev/null 2>&1 &
  export DISPLAY=:7
  sleep 2
  openbox > /dev/null 2>&1 &
fi
picture() {
  if [ $windows ]; then
    powershell -NoProfile -Command "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; \
      \$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; \$i = New-Object Drawing.Bitmap \$b.Width, \$b.Height; \
      [Drawing.Graphics]::FromImage(\$i).CopyFromScreen(\$b.Location, [Drawing.Point]::Empty, \$b.Size); \$i.Save('$(path "$PWD/look")\\$1.png')"
  else
    import -window root "look/$1.png"
  fi
}
failed=
see() {
  local name=$1; shift
  target/release/sambasku-studio "$@" > "look/$name.txt" 2>&1 &
  local app=$!
  sleep 7
  picture "$name"
  if kill -0 $app 2> /dev/null; then kill $app; else echo "$name: the app closed by itself"; failed=1; fi
  wait $app 2> /dev/null || true
  [ -s "look/$name.txt" ] || rm "look/$name.txt"
}
see overview overview 12
see assets assets 12
see video assets 12 layar.mp4
see library library
see settings settings
cp "$work"/logs/* look/
cat "$work/logs/studio.log"
[ ! $failed ]
