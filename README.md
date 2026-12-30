<p align="center">
  <img src="sambasku-v2.svg" alt="SambasKu" width="160" />
</p>

# SambasKu Studio

Aplikasi untuk mengurus episode SambasKu dari satu clue sampai video jadi: episode baru, naskah, suara dan layar, produksi, lalu push. Platform utamanya macOS, dan berjalan juga di Windows dan Linux. Agent bawaannya Claude dan bisa diganti, dan semua yang ia kerjakan terlihat di dalam aplikasi. Dibuat dengan Rust dan [GPUI](https://www.gpui.rs).

Kontennya ada di repo terpisah, [sambasku/content](https://github.com/sambasku/content). Studio tidak punya basis data: yang dibaca dan ditulis adalah file di folder konten itu, jadi perubahan dari agent atau Finder langsung terlihat.

![Overview](docs/overview.jpg)

## Pasang

Unduh dari halaman [Releases](https://github.com/sambasku/studio/releases):

| Sistem | File | Cara pasang |
|---|---|---|
| macOS 12 ke atas | `macos.zip` (Apple Silicon dan Intel) | buka zip, pindahkan ke Applications |
| Windows 10 dan 11 | `windows-x86_64.zip` | buka zip, simpan `SambasKu Studio.exe` di mana saja |
| Linux (Ubuntu 22.04 ke atas) | `linux-x86_64.tar.gz` | buka arsip, jalankan `./install.sh`. Butuh kartu grafis dengan Vulkan |

Aplikasinya belum ditandatangani lewat Apple atau Microsoft, jadi sistem bertanya sekali saat pertama dibuka:

- **macOS:** buka aplikasinya, tutup peringatannya, lalu System Settings > Privacy & Security > Open Anyway.
- **Windows:** More info > Run anyway.

### Pembaruan

Nomor versi tampil di footer sidebar, di kanan jumlah tahap. Studio menanyakan versi baru ke GitHub Releases saat dibuka dan tiap 6 jam. Kalau ada, tombol **Update** muncul di bawah daftar episode dan di Settings > Version. Tombol itu mengunduh file untuk sistemmu, mencocokkan SHA-256-nya dengan yang tercatat di GitHub, lalu menukar aplikasinya. Pekerjaanmu tidak terganggu; versi baru terbuka setelah kamu menekan **Restart**. Kalau gagal di tengah jalan, versi lama tetap dipakai.

- Di macOS, aplikasinya harus sudah dipindahkan ke Applications.
- Versi 0.0.1 belum punya tombol ini, jadi versi berikutnya masih diunduh sendiri.
- Versi dev tidak mengganti dirinya; tombolnya membuka halaman rilis.

Untuk memproduksi video, komputernya juga butuh Git, ffmpeg, Python, dan satu agent (bawaannya Claude Code). Halaman Settings menunjukkan mana yang belum ada. Di Windows dan Linux, ffmpeg juga dipakai untuk memutar suara dan video.

Studio tidak meng-clone repo. Clone sendiri, lalu pilih foldernya di Settings:

```bash
git clone --config core.autocrlf=false https://github.com/sambasku/content.git
git clone https://github.com/sambasku/mobile.git
```

`core.autocrlf=false` perlu di Windows, karena engine membandingkan isi file per baris.

### Versi dev

Build dari kode adalah aplikasi yang berbeda dari unduhan, jadi keduanya bisa terpasang dan terbuka bersamaan:

| | Unduhan | Build sendiri |
|---|---|---|
| Nama | SambasKu Studio | SambasKu Studio Dev |
| Ikon | biasa | berlabel DEV |
| Setting, sesi agent, log, cache | folder sendiri | folder sendiri, saat pertama dibuka disalin dari unduhan |

Folder kontennya tetap satu kalau alamatnya sama. Untuk mencoba hal yang berisiko, arahkan versi dev ke salinan folder konten.

## Settings (⌘,)

![Settings](docs/settings.jpg)

- **Content folder:** folder repo konten di komputer ini. Bisa diganti kapan saja.
- **Repository:** alamat repo tujuan pull dan push.
- **Mobile app:** folder kode aplikasi mobile, tempat agent mencari teks, warna, dan layar aplikasi tanpa mengubahnya. Kalau tidak dipilih, dipakai folder `mobile` di sebelah folder konten. Yang dibaca adalah branch yang sedang aktif di folder itu.
- **Agent:** Claude, Codex, OpenCode, Cursor, atau Hermes, asal program baris perintahnya terpasang dan sudah login. Pilihan ini untuk sesi baru; sesi yang sudah berjalan tetap dengan agent-nya. Mode izin diingat per agent. Login `cursor-agent` terpisah dari login di aplikasi Cursor; kalau belum login, tombol **Sign in** muncul di tab Agent dan membuka browser. Codex dari aplikasi ChatGPT di Mac terdeteksi sendiri; ia membaca file di dalam sandbox tanpa bertanya, dan minta izin untuk setiap perubahan.
- **Permission:** `Ask` bertanya sebelum mengubah file atau menjalankan perintah, `Edits` hanya bertanya untuk perintah, `Auto` bekerja sendiri dan langkah berisiko tetap dicek dulu.
- **Sounds:** suara pendek saat video selesai dirender, narasi selesai, revisi naskah selesai, atau ada yang gagal. Bisa dimatikan.
- **Problem report:** lihat bagian [Kalau ada masalah](#kalau-ada-masalah).
- **Production requirements:** apa yang dibutuhkan untuk membuat video, dengan status "x of y met". Yang berlabel **Optional** (VoiceStudio, Tesseract, data peta) tidak dihitung. Kalau ada yang kurang, tombol salin di barisnya berisi perintah untuk memasangnya.

## Episode baru

Klik **+** (⌘N), tulis satu clue, lalu Create. Claude yang memilih nama folder, judul, fitur, dan karakter, lalu menulis naskah, caption, dan daftar layar yang perlu direkam. Setelah itu kamu review, dan permintaan perubahan ditulis di tab Agent episode itu.

![Episode baru](docs/new-episode.jpg)

Kalau agent hanya menjawab clue-nya tanpa membuat folder episode, klik **Make the episode** di bawah jawabannya. Kalau naskah pertamanya gagal, pakai **Retry**, pilih agent lain, atau hapus episodenya.

- **Category** (kanan atas, tanda #): satu kategori per episode, namanya bebas. Kategori yang sudah dipakai muncul sebagai pilihan. Tombolnya ada di bawah kolom pencarian; klik untuk melihat episode kategori itu saja. Tandanya disimpan di `metadata.json`.
- **Archive** (di baris daftar saat pointer di atasnya, atau di kanan atas): episode hilang dari daftar, foldernya tidak dipindah. Yang diarsipkan terlihat lewat tombol arsip di bawah daftar, dan bisa dikembalikan dari sana. Tandanya disimpan di `metadata.json`.
- **Show in Finder**: klik kanan baris episode, lalu pilih itu. Foldernya terbuka di Finder, atau di Explorer pada Windows.
- **Delete** (kanan atas): setelah kamu setuju, folder episode dan sesi agent-nya pindah ke Trash atau Recycle Bin, jadi masih bisa dikembalikan.

Setiap episode punya sesi sendiri. Claude diberi tahu episode mana yang dibahas dan diminta hanya mengubah folder itu; perubahan di `engine/` atau episode lain harus ditanyakan dulu.

## Halaman

| Tab | Isi |
|---|---|
| Overview | rangkuman, karakter, agent yang mengerjakan, dan riwayat perbaikan |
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

#### Ambil layar SambasKu dengan Maestro

Di **Assets > Requirements**, pilih dulu agent di baris **Maestro**, lalu klik **Screenshot** untuk satu gambar PNG atau **Record** untuk rekaman MP4. **Capture missing** meminta agent itu mengerjakan semua kebutuhan layar yang belum dicentang atau kehilangan file, termasuk yang opsional. Kebutuhan suara dilewati. Kalau episode sudah punya sesi, agent-nya tetap yang itu sampai sesi baru dimulai.

Agent membaca `requirement.md`, naskah dan kode di folder `mobile/` untuk menentukan langkahnya. Ikuti prosesnya di **Agent**. Kalau mode izin meminta persetujuan, periksa perintahnya sebelum menyetujui. Studio menjalankan Maestro dan memeriksa format serta orientasi file. Agent diminta meninjau hasilnya sebelum menautkan file ke `input/` dan mencentang barisnya. File lama tetap ada. Buka hasilnya di **Screens** untuk mengecek teks, gerakan, dan durasi.

Sebelum merekam, Studio memaksa emulator `SambasKu_Studio` ke tema gelap dan menyetel aplikasi staging ke dark, supaya layar baru selaras dengan konten episode sebelumnya.

Pakai mode tamu atau akun demo khusus dengan data fiktif. Jangan masukkan akun pribadi atau mengirim data sungguhan. Kalau layar perlu akses yang belum tersedia, agent diminta membiarkan barisnya terbuka.

**Persiapan sekali di komputer produksi**

1. Pastikan **Settings > Mobile app** menunjuk ke folder kode Flutter. Pasang [Maestro CLI](https://docs.maestro.dev/maestro-cli/how-to-install-maestro-cli), Java 17 atau lebih baru, FFmpeg, Android SDK Platform-Tools dan Android Emulator. Di macOS kamu bisa memasang Maestro dengan `brew install mobile-dev-inc/tap/maestro`. Baris **Maestro** di Settings mengecek keberadaan `maestro`, `adb` dan `ffprobe`.
2. Buat perangkat Android virtual khusus bernama `SambasKu_Studio` di Android Studio. Gunakan orientasi potret. Jalankan `emulator -avd SambasKu_Studio -port 5584` dan tunggu sampai layar utama muncul.
3. Dari folder `mobile/`, pasang build staging yang menyembunyikan kontrol debug. Ulangi langkah ini setiap kali kamu ingin merekam perubahan tampilan aplikasi.

   ```sh
   flutter build apk --debug --flavor staging --dart-define=SCREENSHOT_MODE=true
   adb -s emulator-5584 install -r -t build/app/outputs/flutter-apk/app-staging-debug.apk
   ```

Untuk pengambilan berikutnya Studio bisa menyalakan emulator ini tanpa jendela. Kalau port 5584 dipakai emulator lain, tutup emulator itu dan coba lagi. Studio hanya menjalankan paket staging di perangkat khusus ini.

**Make voice** muncul kalau naskahnya sudah ada, belum ada audio, dan VoiceStudio terpasang. Studio membuka VoiceStudio kalau belum terbuka, menyiapkan dan memeriksa teksnya, lalu membuat suara per karakter. Hasilnya langsung dipakai sebagai audio episode dan mengisi butir "Suara" di daftar kebutuhan. Dengarkan dulu sebelum lanjut. Rekaman yang sudah ada tidak pernah diganti; kalau naskah berubah sesudahnya, tombolnya menjadi **Make the voice again**.

### Script

Copy untuk ditempel ke ElevenLabs, Check menjalankan `check_narasi.py`. Kalau file diubah agent saat kamu sedang mengedit, aplikasi bertanya versi mana yang dipakai.

### Production

Tombol kuning selalu langkah berikutnya, memakai skrip `engine/` yang sama dengan agent. Titik oranye berarti hasilnya lebih lama dari bahannya.

![Production](docs/production.jpg)

### Agent

![Agent](docs/agent.jpg)

Setiap langkah tampil saat terjadi: berpikir, membaca, mencari, menjalankan perintah, dan mengubah file. Klik satu langkah untuk melihat output atau diff-nya. Kalau agent butuh izin atau bertanya, statusnya **Needs your answer** dan panel jawabannya muncul di bawah: pilih opsinya, tulis jawaban sendiri kalau agent menerimanya, atau klik **Skip**. Pertanyaan selalu ditampilkan, juga di mode Auto. Yang ditolak otomatis hanya permintaan yang tidak bisa ditampilkan, misalnya yang meminta kata sandi, dan tercatat di log. **Always allow** menghentikan pertanyaan itu untuk seterusnya (mode Auto). Agent selain Claude bisa menjalankan perintah yang ia anggap aman tanpa bertanya, dan mode Auto-nya tidak memeriksa langkah berisiko.

- **Model dan effort:** tombol di sebelah nama agent. Daftarnya ditanyakan ke program agent itu sendiri, pilihannya diingat per agent, dan berlaku juga di sesi yang sedang terbuka mulai pesan berikutnya. Effort hanya muncul kalau agent atau modelnya punya.
- **Pesan panjang:** kolomnya ikut meninggi. Enter mengirim, Shift+Enter membuat baris baru.
- **Pesan yang sudah dikirim:** teksnya bisa diseleksi, lalu disalin dengan ⌘C.
- **Retry:** muncul di bawah giliran yang gagal atau dihentikan, untuk mengirim permintaan yang sama lagi. Nama agent di sebelahnya menyerahkan pekerjaan ke agent itu.
- **Ganti agent:** misalnya karena agent A kena limit. Klik nama agent di atas percakapan, atau nama agent lain di samping Retry. Percakapannya tetap terlihat, dan agent baru menerima ringkasan: permintaanmu, file yang sudah diubah, perintah terakhir, dan alasan berhenti. Ia melanjutkan dari situ.
- **Agent yang mengerjakan:** daftar episode menampilkan singkatan agent terakhir (Cl, Cx, Cu, Op, He), dan `+1` kalau ada agent lain. Arahkan kursor untuk nama lengkapnya. Rinciannya ada di History, disimpan di `videos/NN_slug/agents.jsonl` dan ikut di-commit. Yang lebih lama dibaca dari commit.

![Izin](docs/permission.jpg)

Sesi tersimpan di komputer ini, tidak ikut ke repo (di macOS: `~/Library/Application Support/SambasKu Studio/sessions`). Setelah aplikasi ditutup, pesan berikutnya melanjutkan sesi yang sama.

## Workspace

Nama di atas kolom pencarian menunjukkan episode siapa yang sedang dibuka. **Main content** adalah repo konten utama dan selalu jadi default. Klik namanya untuk pindah atau membuat workspace sendiri.

- Workspace adalah folder terpisah dengan `videos/`, `notes.md`, dan aturannya sendiri di `AGENTS.md`. Nomor episodenya mulai dari 01, dan sesi agent-nya juga terpisah.
- Engine, panduan, karakter, dan musik tersambung ke repo utama, tidak disalin. Begitu repo utama di-pull, semua workspace ikut terbaru. Di Windows, file seperti `SKILL.md` disalin ulang setiap kali workspace dibuka.
- Agent diberi tahu bahwa isi repo utama hanya untuk dibaca. Studio menolak perubahan file di sana lewat alat edit agent. Perintah terminal tetap mengikuti mode izin, jadi periksa perintahnya sebelum memilih Allow, terutama di mode `Auto`.
- Masukan yang ditulis di **Guides & Library** sebuah workspace menjadi aturan workspace itu saja, dan hanya `AGENTS.md`-nya yang bisa diedit di sana. Karakter dan musik baru ditambahkan dari **Main content**.
- Workspace belum menjadi repo Git. Kalau mau disimpan di GitHub, jalankan `git init` di foldernya; `.gitignore`-nya sudah melewatkan semua yang dipinjam. Di komputer lain, clone lalu pilih **Open existing...**, dan Studio menyambungkannya ke repo utama di sana.
- Tanda silang di daftar hanya mengeluarkan workspace dari daftar, foldernya tetap ada.

## Guides & Library (⌘0)

![Library](docs/library.jpg)

Tempat untuk hal yang berlaku bagi semua episode berikutnya: panduan (`SKILL.md` dan `skill/`), karakter, dan musik. Tulis masukanmu, misalnya "hook jangan mulai dengan pertanyaan", lalu Claude mengubah panduan atau menambah aset di repo konten. Gambar karakter dan MP3 bisa diseret ke halaman ini.

- Di kanan ada isinya sekarang: panduan bisa dibaca dan diedit, musik bisa diputar.
- **Edit panduan langsung:** klik `SKILL.md`, `AGENTS.md`, atau file `skill/`, lalu **Edit**. **Save** (⌘S) menyimpan, **Done** menyimpan lalu kembali ke tampilan baca. Kalau agent mengubah file yang sama saat kamu mengetik, Studio bertanya versi mana yang dipakai.
- File yang kamu berikan disalin dulu ke `work/inbox` di folder konten, yang tidak ikut ke repo. Claude yang memindahkannya ke tempatnya.
- Perubahannya belum terkirim sampai kamu Push, jadi bisa dicek dulu.

## Kalau ada masalah

Setiap pesan gagal punya tombol **Send report**, dan tombol yang sama ada di Settings. Tombol itu membuka email ke mail@sambasku.com yang sudah terisi: apa yang gagal, trace-nya, versi aplikasi dan sistem, halaman yang sedang dibuka, dan baris log terakhir. Kamu yang menekan kirim, jadi isinya bisa dibaca dulu. Token, nama folder pribadi, dan alamat email disamarkan.

Kalau aplikasinya berhenti mendadak, trace-nya disimpan dan ditawarkan saat dibuka lagi.

| Sistem | Folder log |
|---|---|
| macOS | `~/Library/Logs/SambasKu Studio` |
| Windows | `%LOCALAPPDATA%\SambasKu Studio\logs` |
| Linux | `~/.local/state/sambasku-studio/logs` |

## Sinkronisasi Git

Di bawah daftar episode, pilih Pull (⇧⌘L) untuk mengambil perubahan atau buka dialog Git (⇧⌘P).

- **Sync** mengambil perubahan lalu mengirim commit lokal. File yang belum kamu commit tetap di komputer.
- **Commit** menyimpan perubahan yang dicentang secara lokal. Kolom pesannya mulai tiga baris dan ikut meninggi. Enter untuk commit, Shift+Enter untuk baris baru. **Generate** menyuruh agent yang kamu pilih di Settings menulis judul dan isinya dari perubahan yang dicentang (Claude memakai Haiku supaya cepat dan hemat). Kalau agent-nya gagal atau kena limit, pesannya berisi daftar file. Baca dulu sebelum commit.
- **Push** mengirim commit lokal tanpa menarik perubahan. Kalau cabang tujuan sudah lebih maju, gunakan Sync.

Studio tidak pernah melakukan force push.

![Dialog Git](docs/push.jpg)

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

Di Windows dan Linux, ⌘ adalah Ctrl.

| Tombol | Fungsi |
|---|---|
| ⌘N | Episode baru |
| ⌘F | Cari |
| ⌘V | Tempel gambar atau file |
| ⌘S | Simpan teks |
| ⌘1 sampai ⌘5 | Pindah tab |
| ⌘0 | Guides & Library |
| ⌘, | Settings |
| ⇧⌘L, ⇧⌘P | Pull, buka dialog Git |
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

Pakai salinan folder konten untuk uji coba. Argumennya nomor episode dan nama tab, atau `library` dan `settings`.

```bash
./build-app.sh
```

Membuat `SambasKu Studio Dev.app` di folder ini. Butuh Rust 1.99. Di Windows (dengan Visual Studio Build Tools dan Windows SDK) dan Linux cukup `cargo build --release`; paket yang dibutuhkan di Ubuntu ada di `packaging/needs.sh`.

### Rilis

Pekerjaan masuk langsung ke `main`, yang tidak dites otomatis. Tes di ketiga sistem bisa dijalankan kapan saja dengan "Run workflow" di halaman Actions, dan selalu berjalan di pull request. Tag `vX.Y.Z` menjalankan tes lagi dan membuat aplikasi untuk ketiga sistem; hasilnya ada di bagian Artifacts dan di halaman Releases. Untuk membuat rilis, naikkan `version` di `Cargo.toml`, push, lalu beri tag dengan versi yang sama:

```bash
git tag v0.2.0 && git push origin v0.2.0
```

| Kode | Isi |
|---|---|
| `src/episode.rs`, `needs.rs`, `assets.rs` | episode, daftar kebutuhan, memasukkan file |
| `src/agent.rs`, `sessions.rs` | daftar agent, bicara dengan Claude, sesi yang disimpan |
| `src/models.rs` | model dan effort yang ditawarkan tiap agent |
| `src/codex.rs` | menerjemahkan `codex app-server` ke protokol yang sama |
| `src/acp.rs` | agent lain lewat [Agent Client Protocol](https://agentclientprotocol.com) |
| `src/library.rs` | panduan, karakter, dan musik untuk semua episode |
| `src/history.rs`, `git.rs` | riwayat perbaikan, pull dan push |
| `src/pipeline.rs`, `job.rs`, `tools.rs` | langkah produksi, prosesnya, dan alat yang dibutuhkan |
| `src/media.rs`, `stream.rs`, `pasteboard.rs` | pratinjau, pemutar macOS, pemutar lewat ffmpeg, clipboard |
| `src/update.rs` | cek rilis baru, unduh, dan tukar aplikasinya |
| `src/system.rs` | beda macOS, Windows, dan Linux; unduhan dan dev |
| `src/report.rs`, `chime.rs` | log, trace, laporan masalah; suara pendek |
| `src/settings.rs`, `text.rs` | setting dan teks tampilan |
| `src/ui/` | jendela, tema, komponen, animasi |
| `packaging/`, `.github/` | paket untuk tiga sistem, tes dan build otomatis |
| `locales/en.json` | semua teks tampilan; bahasa lain tinggal menambah file dengan kunci yang sama |

Aturan kode dan tampilan ada di [AGENTS.md](AGENTS.md).
