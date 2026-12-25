# SambasKu Studio

Aplikasi macOS untuk mengurus episode SambasKu: memasukkan suara dan layar, menyunting naskah, lalu menjalankan produksi. Dibuat dengan Rust dan [GPUI](https://www.gpui.rs). Tidak ada basis data: yang dibaca dan ditulis adalah berkas di `videos/`, jadi perubahan dari agent atau Finder langsung terlihat.

![Bahan](docs/bahan.jpg)

## Pasang

```bash
./build-app.sh
```

Hasilnya `SambasKu Studio.app` di folder ini. Biarkan di sini, karena aplikasi mencari `content_video` dari lokasinya sendiri. Seret ke Dock kalau mau cepat dibuka. Butuh Rust 1.99, `ffmpeg`, dan `.venv-video` yang sama dengan `engine/`.

## Sidebar

Episode terbaru di atas, yang paling lama di paling bawah. Warna ikon menunjukkan tahapnya:

| Warna | Tahap |
|---|---|
| Abu | Naskah |
| Merah muda | Butuh suara |
| Oranye | Butuh layar |
| Putih | Siap produksi |
| Kuning | Diproduksi |
| Hijau | Diunggah |

Bar di bawah daftar menghitung tiap tahap. Klik untuk menyaring, klik lagi untuk kembali.

## Bahan

- **Seret** file ke halaman, ke baris Kebutuhan, atau langsung ke episode di sidebar.
- **Tempel** dengan ⌘V: gambar dari clipboard atau file yang disalin di Finder. Gambar yang ditempel langsung minta nama.
- Satu suara baru langsung jadi narasi, yang lama pindah ke `input/asli/`. Beberapa suara sekaligus dianggap klip dan masuk `input/asli/`.
- File yang dilepas di baris Kebutuhan diberi nama sesuai barisnya, lalu barisnya tercentang di `requirement.md`.
- File asal tidak dipindah, file lama tidak ditimpa, dan yang dibuang masuk ke Trash.
- Seret gambar langsung dari browser belum bisa. Salin gambarnya, lalu ⌘V.

![Lihat gambar](docs/gambar.jpg)

## Naskah

ElevenLabs, VoiceStudio, Caption, naskah lengkap, dan kebutuhan layar. **Salin** untuk ditempel ke ElevenLabs, **Cek** menjalankan `check_narasi.py`. Kalau file diubah agent saat kamu sedang mengedit, aplikasi bertanya versi mana yang dipakai.

![Naskah](docs/naskah.jpg)

## Produksi

Tombol kuning di kanan bawah selalu langkah berikutnya. Langkahnya memakai skrip `engine/` yang sama dengan agent. Bagian Adegan tetap ditulis Claude: **Salin perintah**, lalu tempel di sesi Claude Code baru. Titik oranye berarti hasilnya lebih lama dari bahannya.

![Produksi](docs/produksi.jpg)

## Episode baru

Tombol **+** di atas daftar menjalankan `engine/new_episode.py` dengan nomor berikutnya.

![Episode baru](docs/episode-baru.jpg)

## Pintasan

| Tombol | Fungsi |
|---|---|
| ⌘N | Episode baru |
| ⌘F | Cari |
| ⌘V | Tempel gambar atau file |
| ⌘S | Simpan teks |
| ⌘1 ⌘2 ⌘3 | Bahan, Naskah, Produksi |
| ↑ ↓ | Pindah episode |
| Esc | Tutup dialog atau gambar |

## Aturan tampilan (masukan Tuan, 2026-12-25)

- Dark saja, tanpa biru. Acuannya [Togok](https://github.com/srctool/togok) dengan abu netral, aksennya kuning SambasKu. Warna lain hanya untuk tahap dan hasil.
- Compact dan clean. Label sesingkat mungkin, penjelasannya di tooltip.
- Pakai ikon garis di tab, judul, dan langkah, supaya tidak membosankan.
- Setiap aksi punya animasi kecil (`src/ui/motion.rs`). Yang berjalan lama tidak digambar di tiap frame, supaya CPU tetap untuk render.
- Logo horizontal + "Studio" di sidebar, logo portrait untuk tempat lain yang membutuhkannya.

## Pengembangan

```bash
cargo test
```

```bash
SAMBASKU_ROOT=/salinan/content_video cargo run -- 25 produksi
```

`SAMBASKU_ROOT` menunjuk salinan untuk uji coba. Argumennya nomor episode dan halaman (`bahan`, `naskah`, `produksi`).

| Kode | Isi |
|---|---|
| `src/episode.rs`, `needs.rs`, `assets.rs` | membaca episode dan daftar kebutuhan, memasukkan file |
| `src/pipeline.rs`, `job.rs` | langkah produksi dan prosesnya |
| `src/pasteboard.rs`, `media.rs` | clipboard macOS, pratinjau dan pemutar suara |
| `src/ui/` | jendela, tema, komponen, animasi |
