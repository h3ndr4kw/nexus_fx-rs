# NexusFX Rust: layar Settings

**Tanggal:** 2026-12-12
**Proyek:** `C:\Dev\projects\nexus_fx-rs` (Rust + gpui), branch `parity-settings-screen`
(bercabang dari `parity-sync-b9040a3`, commit `97e187d`)
**Acuan Dart:** `C:\Dev\projects\nexus_fx`, commit `eec7d17`. Berkas utamanya
`lib/screens/settings_screen.dart` dan `lib/services/settings_service.dart`. Baca dengan
`git -C C:\Dev\projects\nexus_fx show eec7d17:<path>`; repo itu tidak boleh diubah.

Dokumen ini adalah bagian pertama Tahap 2 dari spec
`2026-11-28-nexus-fx-rs-parity-architecture-and-stage1-design.md`. Arsitektur dan aturan di
spec itu dan di `2026-12-09-nexus-fx-rs-susulan-b9040a3-design.md` tetap berlaku. Kalau dokumen
ini berbeda dari keduanya, dokumen ini yang benar untuk layar Settings.

---

## 1. Maksud

Halaman Settings di Rust sekarang hanya menampilkan "The Settings page is not built yet.".
Semua pengaturan yang sudah dibaca aplikasi (tema, huruf terminal, gaya tab, folder log dan
sesi, shell lokal) hanya bisa diubah dengan menyunting `settings.yaml`. Pemilik proyek meminta
halaman itu dibangun seperti di Dart, supaya pengaturan bisa diubah dari dalam aplikasi.

Zoom seluruh antarmuka sengaja ditinggal untuk pekerjaan berikutnya (keputusan pemilik,
2026-12-12): gpui tidak punya pembungkus skala seperti `UiZoom` di Dart, jadi zoom menyentuh
semua tampilan.

## 2. Sasaran, bukan sasaran, dan yang harus dihindari

### Sasaran

- Halaman Settings menampilkan kontrol untuk setiap pengaturan yang **sudah berfungsi** di
  Rust, dengan susunan, teks, ukuran, dan batas nilai seperti Dart `eec7d17`.
- Setiap perubahan langsung berlaku dan langsung tersimpan, tanpa tombol Apply, seperti Dart.
- Tampilan yang sedang terbuka (tab Nexus, terminal, status bar) ikut berubah saat itu juga.
- Font antarmuka (`interface_font`) dibaca, bisa diubah dari halaman, dan dipakai.
- Ekspor dan impor sesi ke/dari JSON bisa dilakukan dari halaman.

### Bukan sasaran

- Baris Zoom dan pemakaian `ui_zoom` (pekerjaan berikutnya).
- Bagian untuk fitur yang belum ada di Rust: Runbooks, Notebook Typography, File Transfers.
- Bagian Keyboard Shortcuts dan dialog F1 (dibangun bersama, nanti).
- Bagian "SSH Session Tab Beacon Indicator" (Pulse Style, Pulse Color) dan kotak "Reduce
  motion": Rust tidak punya denyut tab maupun animasi (spec Tahap 1, atas permintaan pemilik).
- Dialog pengaturan File Explorer, impor OpenSSH/PuTTY, dan fitur Tahap 2 lainnya.

### Yang harus dihindari

- Kontrol yang tidak melakukan apa-apa, atau nilai di layar yang tidak sama dengan yang
  tersimpan.
- Menulis `settings.yaml` yang gagal dibaca saat mulai (aturan lama: berkas yang gagal dibaca
  tidak pernah ditimpa).
- Kunci yang tidak dikenal hilang, atau urutan kunci berbeda dari yang ditulis Dart.
- Ganti folder sesi yang memindah, menghapus, atau menimpa berkas sesi.
- Animasi.
- Tes, agen, atau langkah verifikasi yang membaca atau menulis `%USERPROFILE%\.nexus_fx`,
  `%USERPROFILE%\.nexus_fx-rs`, atau `<Documents>\NexusFX`. Tes memakai folder sementara dan
  dialog pilih-berkas tiruan.

## 3. Batasan

- gpui `prompt_for_paths` hanya menerima: berkas atau folder, satu atau banyak, dan teks
  tombol. Tidak ada folder awal dan tidak ada saringan ekstensi. `prompt_for_new_path`
  menerima folder awal dan nama usulan.
- Tidak ada pemantau berkas: perubahan `settings.yaml` dari luar baru terbaca saat aplikasi
  dimulai lagi. Ini tidak berubah.
- `SettingsStore::update_blocking` menulis seluruh berkas secara atomik dan hanya mengubah
  nilai di memori kalau penulisan berhasil. Store yang gagal dimuat menolak semua penulisan.
- Tampilan lain sudah membaca pengaturan saat digambar (gaya dan lebar tab, ukuran huruf
  status bar, huruf terminal). Tema dan mode tema terminal lewat global `Theme`.
- Komponen yang sudah ada dan harus dipakai: `FuzzyDropdown`, `checkbox`, `text_field`,
  `app_button`, `dart_tooltip`, toast, ikon Material di `crates/nexus-app/assets/icons`
  (ikon baru hanya dari `google/material-design-icons`).
- Aturan build: `cargo ... -j 2`, satu perintah cargo pada satu waktu, tanpa `cargo clean`
  dan tanpa `cargo fmt`.

## 4. Cara yang dipertimbangkan

1. **Halaman yang membaca store saat digambar dan menyimpan tiap perubahan seketika, lalu
   menggambar ulang semua jendela.** Sama dengan alur Dart (`setX` lalu `notifyListeners`).
   Tidak ada lapisan keadaan baru, dan tampilan lain tidak perlu diubah karena sudah membaca
   pengaturan saat digambar. **Dipilih** (pemilik menyerahkan cara membangunnya).
2. Draf di halaman dengan tombol Apply dan Cancel. Lebih sederhana untuk kegagalan simpan,
   tetapi bukan perilaku Dart dan pratinjau langsung hilang. Ditolak.
3. Jalur pemberitahuan tersendiri (global "revisi pengaturan" yang diamati tiap tampilan).
   Lebih eksplisit, tetapi setiap tampilan harus didaftarkan dan tidak ada yang didapat selama
   semua tampilan membaca saat digambar. Ditolak; boleh dipakai pembangun kalau ternyata ada
   tampilan yang menyimpan salinan nilai.

## 5. Halaman

### 5.1 Susunan

Halaman menggantikan `Placeholder` Settings di `Root`. Cara membukanya tidak berubah (item
Settings di sidebar, `ToggleSettings`). Isinya bisa digulir ke bawah, dengan jarak tepi 24 px.

```
Application & Terminal Settings

Theme & Font
──────────────────────────────────────────────────────────────────────
App Theme:            [ Dracula                  v ]
Terminal Theme:       [ Follow App Theme         v ]
Terminal Font:        [ Cascadia Mono            v ]
Terminal Font Size:   [ 13 pt                    v ] [-] [+]  [ >_ nexus@terminal:~ $ (13 pt) ]
Font Weight:           -   400   +    Bold text is 700 (nexus_terminal_font_weight_bold in settings.yaml).
Line Height:           -  120%   +
Cell Width:            -  100%   +
Scroll Speed:          -  100%   +
Interface Font:       [ Courier                    ]
Status Bar Font Size: [-]  11.5 pt  [+]

Session Tabs
──────────────────────────────────────────────────────────────────────
Berlaku untuk semua tab: Nexus, File Explorer, dan Nexus Notebook.
(satu kalimat yang menjelaskan gaya tab terpilih)
Tab Style:            [ Pill                     v ]
Tab Width:            [ Fixed 200 px             v ]

Local Terminal
──────────────────────────────────────────────────────────────────────
Local shell
[ %SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe ] [Browse…] [Use Default]
Using %SystemRoot%\...\powershell.exe  (default)
Applies to local tabs opened after the change. %VARIABLES% are expanded.

Logs
──────────────────────────────────────────────────────────────────────
Logs folder                                        [Use Default] [Choose Folder…]
C:\...\logs  (default)
Sessions folder                                    [Use Default] [Choose Folder…]
C:\...\Sessions  (default)
Session logs (nexus/<date>/). Logs already written stay where they are.

Startup & Sessions
──────────────────────────────────────────────────────────────────────
[x] Show Sessions Manager dialog at startup

Export / Import Sessions
──────────────────────────────────────────────────────────────────────
[ Export Sessions to JSON ]  [ Import Sessions from JSON ]
```

Ukuran, warna, jarak, ikon, dan teks diambil dari sumber Dart: judul halaman 16 px tebal;
judul bagian 13 px tebal berwarna aksen dengan garis 1 px di bawahnya; label baris selebar
140 px, 12 px; dropdown dan kolom teks selebar 280 px; 12 px antarbaris dan 24 px
antarbagian. Teks disalin apa adanya dari Dart, termasuk kalimat berbahasa Indonesia di bagian
Session Tabs, kecuali yang disebut di 8.1.

### 5.2 Kontrol

| Kontrol | Kunci | Nilai |
|---|---|---|
| App Theme | `app_theme` | semua tema, dengan nama palet |
| Terminal Theme | `nexus_terminal_theme_mode` | 5 mode, label Dart |
| Terminal Font | `nexus_terminal_font_family` | 7 pilihan, label Dart |
| Terminal Font Size | `nexus_terminal_font_size` | dropdown 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28, 32 (ditambah nilai sekarang bila tidak ada di daftar), label `N pt`; tombol − dan + mengubah 1 pt dalam 8 sampai 36 |
| Font Weight | `nexus_terminal_font_weight` | 100 sampai 900, langkah 100 |
| Line Height | `nexus_terminal_line_height` | 0,8 sampai 2,0, langkah 0,05, tampil sebagai persen |
| Cell Width | `nexus_terminal_cell_width` | 0,8 sampai 1,5, langkah 0,05, persen |
| Scroll Speed | `nexus_terminal_scroll_speed` | 0,25 sampai 4,0, langkah 0,25, persen |
| Interface Font | `interface_font` | teks bebas, lihat 5.4 |
| Status Bar Font Size | `status_bar_font_size` | 10 sampai 18, langkah 0,5, tampil `N.N pt` |
| Tab Style | `nexus_tab_style` | Pill, Classic, Attached |
| Tab Width | `nexus_tab_width` | 0 (`Auto (fit label)`), 140, 160, 180, 200, 240, 280 (`Fixed N px`) |
| Local shell | `local_shell` | teks bebas, lihat 5.5 |
| Logs folder | `logs_folder` | folder, lihat 5.6 |
| Sessions folder | `sessions_folder` | folder, lihat 5.6 |
| Show Sessions Manager dialog at startup | `show_session_dialog_at_startup` | kotak centang; teksnya juga bisa diklik |

Baris "− nilai +" (Font Weight, Line Height, Cell Width, Scroll Speed) mengikuti `_stepperRow`
di Dart: tombol mati di batas, hasil dibulatkan ke dua desimal, tooltip `Decrease` dan
`Increase`. Baris Font Weight membawa petunjuk tentang tebal huruf bold. Kotak pratinjau di
baris Terminal Font Size memakai huruf terminal terpilih pada ukuran yang dibatasi 10 sampai 18.

### 5.3 Menyimpan dan menerapkan

- Tiap perubahan ditulis lewat `SettingsStore`, di luar thread UI, seperti `set_app_theme`
  sekarang. Setelah penulisan berhasil, semua jendela digambar ulang sehingga halaman dan
  tampilan lain menunjukkan nilai baru.
- Perubahan relatif (tombol − dan +) dihitung dari nilai yang tersimpan saat penulisan
  berlangsung, bukan dari nilai yang terlihat saat diklik, sehingga klik beruntun tidak
  kehilangan langkah.
- App Theme memakai jalur yang sama dengan perintah ganti tema di palette. Terminal Theme
  mengganti `terminal_mode` di global `Theme`, sehingga terminal yang terbuka berganti warna.
- Perubahan huruf terminal mengembalikan zoom per tab, seperti sekarang saat pengaturan huruf
  berubah.
- **Simpan gagal** (termasuk store yang gagal dimuat): toast galat
  `Settings were not saved: <alasan>` selama 4 detik, dan kontrol tetap menunjukkan nilai yang
  tersimpan. Pengecualian yang sudah ada tetap: ganti tema tampil seketika walau tidak
  tersimpan.

### 5.4 Interface Font

- Kunci `interface_font` menjadi kunci yang dikenal: bawaan `Courier`, ditulis sebagai
  `interface_font: "<nama>"` tepat setelah `ui_zoom`, seperti Dart.
- `ui_zoom` ikut menjadi kunci yang dikenal (bawaan 1,0, rentang 0,5 sampai 2,0, di luar
  rentang kembali ke bawaan) dan ditulis di tempat Dart menulisnya, yaitu setelah
  `nexus_terminal_scroll_speed`. Nilainya belum dipakai.
- Kolom teks menyimpan saat Enter dan saat fokus pindah. Nilainya dipangkas, tanda `"` dan
  `\` dibuang, dan nilai kosong kembali ke `Courier` (`setInterfaceFont`).
- Penerapan: kalau namanya font yang terpasang, seluruh antarmuka memakainya, kecuali tempat
  yang punya huruf sendiri (terminal, status bar, kolom monospace). Nilai `Courier` dan nama
  yang tidak terpasang berarti huruf yang dipakai antarmuka Rust hari ini, sehingga tidak ada
  yang berubah bagi pengguna yang tidak menyentuh pengaturan ini.

### 5.5 Local shell

- Kolom teks berhuruf monospace dengan petunjuk berupa shell bawaan
  (`%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`). Menyimpan saat Enter dan
  saat fokus pindah; nilainya dipangkas.
- `Browse…` membuka pemilih berkas dengan tombol `Use This Shell`, mengisi kolom, dan
  menyimpan. `Use Default` hanya tampil kalau nilainya tidak kosong, dan mengosongkannya.
- Baris catatan di bawahnya mengikuti `_buildLocalShellRow`:
  - kosong: `Using <shell bawaan>  (default)`;
  - berupa path (mengandung `\` atau `/`) yang tidak ada setelah `%VARIABEL%` diurai:
    `Not found: <path>. New local tabs fall back to the default.`, berwarna galat;
  - selain itu: `New local tabs start <nilai setelah diurai>`.
- Berlaku untuk tab lokal yang dibuka setelah perubahan; tab yang terbuka tidak disentuh.

### 5.6 Folder log dan folder sesi

- Tiap baris menampilkan folder yang sedang dipakai, dengan `  (default)` kalau pengaturannya
  kosong. `Choose Folder…` membuka pemilih folder dengan tombol `Use This Folder`.
  `Use Default` hanya tampil kalau pengaturannya tidak kosong.
- **Logs folder:** log sesi yang dimulai setelah perubahan masuk ke folder baru. Log yang
  sedang ditulis dan yang sudah ada tetap di tempatnya.
- **Sessions folder:** setelah pengaturan tersimpan, penyimpanan sesi dibuka ulang di folder
  itu dengan aturan yang sama seperti saat aplikasi mulai (spec `b9040a3` bagian 5.1 dan 5.2).
  Kalau pengaturan gagal tersimpan, penyimpanan tidak dibuka ulang. Tab yang terbuka tetap
  tersambung. Pertanyaan "Move sessions to files?" tidak muncul saat itu; seperti di Dart,
  pertanyaan itu hanya muncul saat aplikasi mulai. Folder yang tidak bisa dibaca membuat
  daftar sesi hanya-baca dengan pesan yang sudah ada di dialog Sessions.

### 5.7 Ekspor dan impor sesi

- `Export Sessions to JSON` (tombol utama, ikon unggah): dialog simpan dengan nama usulan
  `nexus_fx_sessions.json`, lalu `SessionManager::export_to_file`. Berhasil: toast sukses
  `Exported to <path>`. Gagal: toast galat berisi alasannya.
- `Import Sessions from JSON` (tombol bergaris, ikon unduh): pemilih berkas, lalu
  `SessionManager::import_from_file(path, merge = true)`: entri dengan id baru ditambahkan dan
  id yang sudah ada mempertahankan salinan lokal. Berhasil: toast sukses
  `Imported sessions from <path>`. Gagal (bukan JSON sesi, daftar sesi hanya-baca): toast
  galat berisi alasannya.

### 5.8 Papan ketik

- Kolom teks menyimpan dengan Enter. Kotak centang yang sedang berfokus berganti dengan Spasi.
- Shortcut global tetap bekerja di halaman ini, seperti di halaman lain.
- Navigasi sidebar dengan panah tidak berubah (Settings tetap bukan item yang dilewati panah).
- Berpindah antarkontrol dengan Tab tidak dibangun di sini. Aplikasi Rust belum punya
  perpindahan Tab yang umum (dialog Properties juga belum), dan itu pekerjaan tersendiri
  untuk seluruh aplikasi.

## 6. Perubahan inti (`nexus-core`)

- Model settings: `interface_font` dan `ui_zoom` seperti di 5.4. Berkas yang ditulis Dart
  `eec7d17` harus terbaca dan tertulis kembali dengan baris yang sama.
- `Workspace`: satu operasi untuk membuka ulang penyimpanan sesi menurut pengaturan saat ini,
  memakai rutin yang sama dengan saat mulai (termasuk aturan impor pertama yang gagal).
- Shell lokal: fungsi murni yang menghasilkan teks catatan 5.5 dan apakah itu galat, dengan
  lingkungan dan pemeriksaan keberadaan berkas sebagai masukan, supaya bisa dites.
- Ekspor dan impor sudah ada di `SessionManager` dan tidak diubah.

## 7. Perubahan aplikasi (`nexus-app`)

- Tampilan baru untuk halaman Settings; `Root` memakainya sebagai pengganti `Placeholder`.
- Komponen kecil baru: baris "− nilai +", tombol kotak 28 px untuk − dan +, baris folder,
  judul bagian.
- `Root` memasang font antarmuka (5.4).
- Ikon baru bila belum ada: unggah berkas dan unduh berkas.
- Komponen yang ada perlu diperluas: `app_button` belum punya ragam berikon, ragam terisi
  warna aksen, dan ragam teks saja (`Use Default`); `FuzzyDropdown` daftar pilihannya tetap,
  sedangkan daftar ukuran huruf bisa bertambah satu nilai.

## 8. Yang berbeda dari Dart

### 8.1 Sengaja berbeda

| Hal | Dart | Rust | Alasan |
|---|---|---|---|
| Baris Zoom | ada | tidak tampil | pekerjaan berikutnya |
| Reduce motion, bagian Beacon | ada | tidak tampil | Rust tanpa animasi dan tanpa denyut tab |
| Runbooks, Notebook Typography, File Transfers, Keyboard Shortcuts | ada | tidak tampil | fiturnya belum ada; tidak ada kontrol palsu |
| Status Bar Font Size | di akhir bagian Beacon | baris terakhir Theme & Font | bagian asalnya tidak ada di Rust |
| Kalimat di bagian Logs | `app.log and session logs (nexus/<date>/). …` | `Session logs (nexus/<date>/). …` | Rust tidak menulis `app.log` |
| Simpan gagal | nilai baru tetap tampil, gagal diam-diam | toast galat, nilai tersimpan yang tampil | layar tidak boleh berbeda dari berkas |
| Impor gagal | galat tidak ditangani | toast galat | sama |
| Pemilih folder | mulai di folder yang sedang dipakai | mulai di tempat pilihan Windows | batasan gpui |
| Pemilih shell dan pemilih JSON | menyaring ekstensi | semua berkas | batasan gpui |
| Dialog simpan ekspor | folder awal pilihan Windows | folder Documents pengguna | gpui meminta folder awal |
| `Courier` sebagai font antarmuka | nama font | berarti huruf antarmuka Rust hari ini | lihat 8.2 |
| `interface_font` di berkas yang berisi `"` atau `\` | dibaca apa adanya, lalu ditulis sebagai baris yang tidak bisa dibaca lagi | kedua karakter itu dibuang saat berkas dibaca | berkas tetap bisa dibaca kedua aplikasi |
| Tab antarkontrol | ada | belum ada | belum ada di seluruh aplikasi Rust; pekerjaan tersendiri |

### 8.2 Tidak bisa diperiksa tanpa layar

Pembangun tidak bisa melihat layar. Yang berikut dicatat di ledger visual baru
(`docs/superpowers/plans/`) untuk diperiksa pemilik terhadap Dart:

- Rupa halaman: jarak, ukuran, warna, ikon, dan kotak pratinjau huruf terminal.
- Huruf antarmuka bawaan. Di Dart nilai bawaannya `Courier`. Kalau antarmuka Dart di layar
  pemilik ternyata berhuruf mesin tik, padanan `Courier` di Rust perlu diganti.
- Font antarmuka pilihan: apakah kolom teks, menu, dan dialog ikut berganti.
- Gulir halaman dan letak dropdown di dekat tepi bawah jendela.

## 9. Cara membuktikan selesai

- Tes inti: kunci baru terbaca, terpangkas, dan tertulis di tempat Dart menulisnya; berkas
  tulisan Dart tidak berubah barisnya setelah ditulis ulang; buka ulang penyimpanan sesi
  (folder kosong, folder berisi, folder tak terbaca, impor pertama gagal); teks catatan shell.
- Tes aplikasi, dengan jendela tes dan folder sementara:
  - tiap kontrol: satu aksi mengubah nilai di store dan di berkas, dan tampilan terkait
    berubah (lebar tab, ukuran huruf status bar, warna terminal);
  - tombol − dan + mati di batas; klik beruntun tidak kehilangan langkah;
  - kolom teks menyimpan saat Enter dan saat fokus pindah;
  - store yang gagal dimuat: toast galat, berkas tidak tersentuh, nilai di layar tidak berubah;
  - pemilih folder dan berkas ditirukan: pilih, batal, `Use Default`;
  - ganti folder sesi: daftar sesi di dialog Sessions berasal dari folder baru, dan tidak ada
    berkas yang dipindah atau dihapus di folder lama;
  - ekspor lalu impor di folder sementara, serta impor berkas yang bukan JSON sesi;
  - bagian yang bukan sasaran tidak ada di halaman.
- `cargo test --workspace -j 2` lulus, `cargo clippy --workspace --all-targets -j 2 -- -D warnings`
  bersih, build rilis tanpa peringatan, dan `nexus-app.exe --smoke` di folder sementara
  keluar 0.
- Ledger visual untuk pemilik ditulis.

## 10. Diserahkan ke pembangun

- Susunan berkas dan nama modul, bagian dalam komponen, dan nama selektor tes (pakai nama
  `ValueKey` Dart bila ada).
- Cara menggambar ulang setelah simpan, selama semua tampilan yang terbuka menunjukkan nilai
  baru.
- Cara menirukan pemilih folder dan berkas di tes kalau platform tes gpui tidak menyediakannya.
- Pemetaan warna Dart ke palet Rust yang sudah ada, dan nilai piksel yang tidak disebut di
  sini (ambil dari sumber Dart).
- Apakah halaman memakai batang gulir; ikuti halaman Properties.

## 11. Keputusan yang saya ambil sendiri

1. Cara membangun: simpan seketika lalu gambar ulang semua jendela (bagian 4).
2. Bagian untuk fitur yang belum ada tidak ditampilkan sama sekali, bukan ditampilkan mati.
3. Status Bar Font Size dipindah ke akhir Theme & Font.
4. `Courier` dan nama font yang tidak terpasang berarti huruf antarmuka Rust hari ini.
5. `ui_zoom` dibaca dan ditulis sekarang walau belum dipakai, supaya susunan berkas sama
   dengan Dart.
6. Teks Dart disalin apa adanya, termasuk kalimat yang menyebut tab File Explorer dan Nexus
   Notebook yang belum ada di Rust.
7. Kalimat di bagian Logs tidak menyebut `app.log`.
8. Simpan gagal dan impor gagal memunculkan toast galat (8.1).
9. Dialog simpan ekspor mulai di folder Documents pengguna.
10. Pertanyaan pindah sesi tidak muncul saat folder sesi diganti dari halaman ini, seperti Dart.
11. Perpindahan Tab antarkontrol tidak dibangun di pekerjaan ini (5.8).

Dokumen ini sudah dibaca seorang pembaca baru dari sudut pandang pembangun (2026-12-12);
tidak ada pertanyaan penting yang tersisa. Tiga catatannya masuk ke bagian 5.8 dan 7.
