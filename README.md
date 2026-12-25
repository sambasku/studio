# SambasKu Studio

Aplikasi macOS untuk mengurus episode SambasKu dari satu clue sampai video jadi: episode baru, naskah, suara dan layar, produksi, lalu push. Agent-nya Claude, dan semua yang ia kerjakan terlihat di dalam aplikasi. Dibuat dengan Rust dan [GPUI](https://www.gpui.rs).

Kontennya ada di repo terpisah, [sambasku/content](https://github.com/sambasku/content). Studio tidak punya basis data: yang dibaca dan ditulis adalah file di folder konten itu, jadi perubahan dari agent atau Finder langsung terlihat.

![Overview](docs/overview.jpg)

## Pasang

```bash
./build-app.sh
```

Hasilnya `SambasKu Studio.app` di folder ini. Boleh dipindah ke mana saja, misalnya Applications. Butuh Rust 1.99.

Saat dibuka pertama kali, pilih folder konten yang sudah ada, atau clone dari GitHub lewat tombol yang sama.

## Settings (⌘,)

![Settings](docs/settings.jpg)

- **Content folder:** folder repo konten di Mac ini. Bisa diganti kapan saja.
- **Repository:** alamat repo tujuan pull dan push.
- **Agent:** Claude. Agent lain ditambah di `src/agent.rs`.
- **Permission:** `Ask` bertanya sebelum mengubah file atau menjalankan perintah, `Edits` hanya bertanya untuk perintah, `Auto` bekerja sendiri dan langkah berisiko tetap dicek dulu.
- **Production requirements:** apa yang dibutuhkan untuk membuat video, dengan status "x of y met". Yang berlabel **Optional** (VoiceStudio, Tesseract, data peta) tidak dihitung. Kalau ada yang kurang, tombol salin di barisnya berisi perintah untuk memasangnya.

## Episode baru

Klik **+** (⌘N), tulis satu clue, lalu Create. Claude yang memilih nama folder, judul, fitur, dan karakter, lalu menulis naskah, caption, dan daftar layar yang perlu direkam. Setelah itu kamu review, dan permintaan perubahan ditulis di tab Agent episode itu.

![Episode baru](docs/new-episode.jpg)

Setiap episode punya sesi sendiri. Claude diberi tahu episode mana yang dibahas dan diminta hanya mengubah folder itu; perubahan di `engine/` atau episode lain harus ditanyakan dulu.

## Halaman

| Tab | Isi |
|---|---|
| Overview | rangkuman, karakter, dan riwayat perbaikan |
| Assets | suara, layar, dan daftar kebutuhan |
| Script | naskah, ElevenLabs, VoiceStudio, caption, kebutuhan |
| Production | langkah produksi dan video jadi |
| Agent | yang sedang dikerjakan Claude |

### Overview

Riwayatnya seperti daftar commit di GitHub. Isinya diambil dari `notes.md`, bagian retro di `narasi.md`, dan commit yang menyentuh episode itu. Klik satu baris untuk membaca detailnya.

### Assets

![Assets](docs/assets.jpg)

- **Seret** file ke halaman, ke satu baris kebutuhan, atau ke episode di sidebar. **Tempel** dengan ⌘V.
- File disalin ke `videos/NN/input/`. File asalnya tidak dipindah, file lama tidak ditimpa, dan yang dibuang masuk ke Trash.
- File yang dilepas di baris kebutuhan langsung terhubung. File yang sudah ada di Screens juga bisa diseret ke barisnya, tanpa disalin ulang. Tautannya ditulis di `requirement.md`, jadi agent juga membacanya:

  ```
  - [x] **1. Beranda** (wajib, beat 2): chip terlihat jelas. Berkas: `input/01_beranda.png`.
  ```

  Statusnya **Linked** kalau file ada, **File missing** kalau tertulis tapi filenya hilang, dan **Required** atau **Optional** kalau belum diisi.
- Satu suara baru langsung jadi narasi, yang lama pindah ke `input/asli/`. Beberapa suara sekaligus dianggap klip.
- Gambar dan video dibuka di dalam aplikasi, dengan play, pause, progres, dan layar penuh.
- Seret gambar langsung dari browser belum bisa. Salin gambarnya, lalu ⌘V.

![Pemutar video](docs/video.jpg)

### Script

Copy untuk ditempel ke ElevenLabs, Check menjalankan `check_narasi.py`. Kalau file diubah agent saat kamu sedang mengedit, aplikasi bertanya versi mana yang dipakai.

### Production

Tombol kuning selalu langkah berikutnya, memakai skrip `engine/` yang sama dengan agent. Titik oranye berarti hasilnya lebih lama dari bahannya.

![Production](docs/production.jpg)

### Agent

![Agent](docs/agent.jpg)

Setiap langkah tampil saat terjadi: berpikir, membaca, mencari, menjalankan perintah, dan mengubah file. Klik satu langkah untuk melihat output atau diff-nya. Kalau Claude butuh izin, pertanyaannya muncul di bawah. **Always allow** menghentikan pertanyaan itu untuk seterusnya (mode Auto).

![Izin](docs/permission.jpg)

Sesi tersimpan di Mac ini (`~/Library/Application Support/SambasKu Studio/sessions`), tidak ikut ke repo. Setelah aplikasi ditutup, pesan berikutnya melanjutkan sesi yang sama.

## Pull dan push

Baris di bawah daftar episode menunjukkan repo dan jumlah perubahan yang belum dikirim. Pull (⇧⌘L) hanya berjalan kalau tidak menimpa perubahanmu. Push (⇧⌘P) menampilkan apa saja yang berubah, dan hanya yang kamu centang yang dikirim. Tidak pernah force push.

## Warna tahap

| Warna | Tahap |
|---|---|
| Abu | Script |
| Merah muda | Audio, butuh suara |
| Oranye | Screens, butuh layar |
| Putih | Ready, siap produksi |
| Kuning | Video, sudah diproduksi |
| Hijau | Published, sudah diunggah |

Bar paling bawah menghitung tiap tahap. Klik untuk menyaring.

## Pintasan

| Tombol | Fungsi |
|---|---|
| ⌘N | Episode baru |
| ⌘F | Cari |
| ⌘V | Tempel gambar atau file |
| ⌘S | Simpan teks |
| ⌘1 sampai ⌘5 | Pindah tab |
| ⌘, | Settings |
| ⇧⌘L, ⇧⌘P | Pull, push |
| ↑ ↓ | Pindah episode |
| ← → | File sebelumnya dan berikutnya |
| Spasi | Play atau pause |
| F | Layar penuh |
| Esc | Tutup |

## Pengembangan

```bash
cargo test
```

```bash
SAMBASKU_ROOT=/salinan/konten SAMBASKU_SETTINGS=/salinan/settings.json cargo run -- 25 production
```

Pakai salinan folder konten untuk uji coba. Argumennya nomor episode dan nama tab.

| Kode | Isi |
|---|---|
| `src/episode.rs`, `needs.rs`, `assets.rs` | episode, daftar kebutuhan, memasukkan file |
| `src/agent.rs`, `log.rs` | bicara dengan Claude, sesi yang disimpan |
| `src/history.rs`, `git.rs` | riwayat perbaikan, pull dan push |
| `src/pipeline.rs`, `job.rs`, `tools.rs` | langkah produksi, prosesnya, dan alat yang dibutuhkan |
| `src/media.rs`, `pasteboard.rs` | pratinjau, pemutar suara, clipboard |
| `src/settings.rs`, `text.rs` | setting dan teks tampilan |
| `src/ui/` | jendela, tema, komponen, animasi |
| `locales/en.json` | semua teks tampilan; bahasa lain tinggal menambah file dengan kunci yang sama |

Aturan kode dan tampilan ada di [AGENTS.md](AGENTS.md).
