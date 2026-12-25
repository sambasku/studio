#!/usr/bin/env bash
# Make a small content folder with made-up episodes at $1, to look at the app without the real content.
set -e
root=$1
say() { mkdir -p "$(dirname "$root/$1")" && printf '%b' "$2" > "$root/$1"; }
say engine/config.py ''
say SKILL.md '# Panduan video\n\nInti aturan.\n\n- Hook di tiga detik pertama\n- Teks besar, satu ide per beat\n'
say skill/audio.md '# Suara dan musik\n\nMusik pelan di bawah narasi.\n'
say skill/karakter.md '# Karakter\n\n| Nama | Peran |\n|---|---|\n| Gufron | presenter |\n'
say asset_library/backsound/catalog.json '{"lagu_contoh.mp3": {"status": "izin"}}\n'
say notes.md '# Notes\n'
for i in 01 02 03 04 05 06 07 08 09 10 11 12; do
  say "videos/${i}_contoh/narasi.md" "---\njudul: \"Contoh episode $i\"\nfitur: Kamus\npresenter: gufron\n---\n\n# Naskah\n\nHalo semua.\n"
  say "videos/${i}_contoh/elevenlabs.txt" 'Gufron: Halo semua.\n'
  say "videos/${i}_contoh/requirement.md" '# Requirement\n\n- [ ] **1. Beranda** (wajib, beat 2): chip terlihat jelas.\n- [ ] **2. Kamus** (opsional, beat 5): boleh kosong.\n'
  say "videos/${i}_contoh/metadata.json" "{\"status\": $([ "$i" -lt 9 ] && echo true || echo false)}\n"
done
make() { mkdir -p "$(dirname "$root/$2")" && ffmpeg -v error -y -f lavfi -i "$1" ${3:+-f lavfi -i "$3"} -shortest "$root/$2"; }
make "sine=f=330:d=20" asset_library/backsound/lagu_contoh.mp3
make "sine=f=440:d=12" videos/12_contoh/input/narasi.mp3
make "testsrc2=s=540x1170:r=30:d=10" videos/12_contoh/input/layar.mp4 "sine=f=300:d=10"
ffmpeg -v error -y -f lavfi -i "testsrc=s=540x1170" -frames:v 1 "$root/videos/12_contoh/input/beranda.png"
mkdir -p "$root/asset_library/sprites/gufron/head"
ffmpeg -v error -y -f lavfi -i "color=c=orange:s=200x220" -frames:v 1 "$root/asset_library/sprites/gufron/head/head_smile.png"
git -C "$root" init --quiet --initial-branch=main
git -C "$root" add -A
git -C "$root" commit --quiet -m "Sample"
