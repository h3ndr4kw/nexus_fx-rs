# NexusFX Rust: arsitektur dua lapis dan Tahap 1

> **Susulan:** perubahan aplikasi Dart sampai commit `b9040a3` (sesi sebagai berkas, dialog dan
> status bar baru, overlay akhir sesi) ada di
> `2026-12-09-nexus-fx-rs-susulan-b9040a3-design.md`. Untuk hal yang dibahas di sana, dokumen
> itulah yang berlaku.

**Tanggal:** 2026-11-28
**Proyek:** `C:\Dev\projects\nexus_fx-rs` (Rust + gpui)
**Acuan:** `C:\Dev\projects\nexus_fx` (Flutter/Dart), commit `313ba7f` (2026-11-28)

Dokumen ini menggantikan spec lama bertanggal 2026-10-30 di folder yang sama. Spec lama
sudah tidak sesuai dengan aplikasi Dart yang sekarang dan tidak boleh dipakai sebagai acuan.

---

## 1. Maksud

Membuat versi Rust + gpui dari NexusFX yang tampilan dan perilakunya sama dengan versi Dart,
dengan semua fitur benar-benar berfungsi, supaya pemilik proyek bisa menilai seperti apa
hasilnya di Rust. Setelah itu versi Rust menjadi dasar pengembangan baru: penjadwalan tugas
untuk otomasi, dan mungkin dukungan AI agent.

Pekerjaan ini dibagi empat tahap. Dokumen ini menetapkan arsitektur untuk semua tahap dan
merinci Tahap 1. Tahap 2 sampai 4 masing-masing mendapat dokumen desain dan rencana sendiri.
(Bagian pertama Tahap 2, layar Settings, ada di `2026-12-12-nexus-fx-rs-layar-settings-design.md`.)

| Tahap | Isi | Hasil yang bisa dicoba |
|---|---|---|
| 1 | Fondasi inti, kerangka aplikasi, dialog Sessions, koneksi SSH dan shell lokal, terminal ghostty-vt, tab dan split | Buka aplikasi, pilih sesi, konek, bekerja di terminal |
| 2 | Sisa tab Nexus (find, command pane, snippets, fullscreen, drag tab), layar Settings, impor sesi, dialog shortcut | Tab Nexus dan Settings lengkap |
| 3 | Nexus Notebook (sidebar runbook) | Notebook lengkap |
| 4 | File Explorer, SFTP, transfer, status bar transfer | File Explorer lengkap |

## 2. Sasaran, bukan sasaran, dan yang harus dihindari

### Sasaran (seluruh program)

- Tata letak, ukuran, warna, font, ikon, teks, shortcut, dan perilaku sama dengan Dart pada
  commit acuan.
- Semua kontrol yang tampil berfungsi sungguhan.
- Terminal memakai ghostty-vt.
- Format file data sama dengan Dart.
- Semua aksi aplikasi bisa dipanggil tanpa UI.

### Bukan sasaran

- Animasi sonar/radar di tab SSH beserta pengaturannya (Pulse Style, Pulse Color). Tab memakai
  titik status polos 8 px. Kunci `nexus_pulse_style` dan `nexus_pulse_color` tetap dijaga di
  file settings, tapi tidak ditampilkan.
- Scheduler dan AI agent. Inti hanya disiapkan untuk mereka.
- Kesamaan per piksel untuk rendering huruf dan efek ripple Material.
- Linux dan macOS. Sasaran hanya Windows 10/11 x64, sama seperti Dart.
- Kode Dart yang tidak terpakai dari tab Nexus: koneksi multiplexed-master, cluster-OAM,
  hop `ssh -tt`; `TableColumnFilterHeader`; pembaca `gilan_dashboard`, `nodes_page_view`,
  `tools_page_view`, `pinned_tools`; plugin tool dari `NexusToolRegistry`.
- Perubahan Dart setelah commit acuan. Itu dibawa belakangan sebagai susulan.

### Yang harus dihindari

- Merusak data Dart yang ada (`sessions.json`, `settings.yaml`).
- Kontrol palsu: kolom teks tanpa kursor/seleksi/clipboard, tombol atau menu tanpa aksi.
  Pengecualian satu-satunya: field yang di Dart sendiri hanya disimpan (bagian 7.2).
- Logika yang hanya bisa dijangkau lewat state UI.
- Membawa perilaku dari spec lama yang berbeda dari Dart (lihat bagian 7).

## 3. Batasan

- Rust 1.99, edition 2024, target `x86_64-pc-windows-msvc`.
- `gpui-pre = "=0.3.10"`. `gpui-component = "0.8.1"` mengunci versi gpui yang sama.
- `ghostty-vt = "0.9.0"` (libghostty-vt 1.0.1). Di MSVC library siap pakainya hanya bisa
  di-link dengan lld. `.cargo/config.toml` proyek harus berisi:

  ```toml
  [env]
  GHOSTTY_VT_PREBUILT_MSVC = "1"

  [target.x86_64-pc-windows-msvc]
  linker = "rust-lld"
  ```

  Build pertama mengunduh library dari `release.files.ghostty.org` dan memeriksa sha256-nya.
- Handle ghostty-vt bersifat `!Send + !Sync`: satu terminal dijalankan dari satu thread.
- Sudah diuji di mesin ini (2026-11-28, program uji di `C:\Dev\temp\ghostty-vt-spike`):
  build debug lolos, ter-link bersama gpui dengan fitur `windows-manifest`, jendela terbuka,
  reflow bekerja. **Belum diuji:** build `--release`. Ini harus dibuktikan di awal Tahap 1.

## 4. Cara yang dipertimbangkan

**Struktur proyek**

- **A. Lanjutkan struktur yang ada.** Cepat, tapi kolom teks yang ada hanya menampilkan nilai
  plus karakter `│`, seluruh layar ditangani satu `MainWorkspace`, dan scheduler nantinya
  harus menembus state UI.
- **B. Dua lapis: inti tanpa UI dan UI gpui yang dibangun ulang.** Lapisan bawah yang layak
  dipindah ke inti dan dilengkapi; UI dibangun ulang dari source Dart. **Dipilih pemilik
  proyek.** Alasannya: hanya ini yang memenuhi "semua berfungsi" sekaligus memberi tempat
  untuk scheduler dan AI agent.
- **C. Tulis ulang total.** Membuang klien SSH, pengelola sesi, dan parser yang sudah jalan
  tanpa keuntungan.

**Mesin terminal**

- `vt100` (yang sekarang): parser sederhana, tidak menata ulang teks saat resize.
- `alacritty_terminal`: murni Rust, dipakai terminal Zed di gpui, tapi penerjemah tombol dan
  mouse harus ditulis sendiri.
- **ghostty-vt: diminta pemilik proyek dan dipilih** setelah uji build lolos. Sudah membawa
  penerjemah tombol, mouse, dan paste. Cadangan bila crate pembungkusnya bermasalah:
  `alacritty_terminal`, lewat antarmuka di bagian 5.3.

## 5. Arsitektur

### 5.1 Dua crate

Proyek menjadi Cargo workspace:

```
nexus_fx-rs/
├── .cargo/config.toml
├── Cargo.toml                 (workspace)
└── crates/
    ├── nexus-core/            tanpa ketergantungan pada gpui
    └── nexus-app/             binary gpui, bergantung pada nexus-core
```

`nexus-core` tidak boleh bergantung pada gpui atau crate UI apa pun. Aturan ini yang menjamin
scheduler dan AI agent nanti bisa memakainya.

```
UI gpui    ─┐
Scheduler  ─┼─▶  nexus-core
AI agent   ─┘
```

### 5.2 Isi `nexus-core`

| Modul | Tugas | Tahap |
|---|---|---|
| `paths` | Lokasi folder data, log, runbook | 1 |
| `settings` | Baca/tulis `settings.yaml` format Dart | 1 |
| `sessions` | Model, pengelola, brankas kredensial | 1 |
| `known_hosts` | Simpanan host key, alur percaya-saat-pertama | 1 |
| `terminal` | Mesin terminal di balik antarmuka, bingkai siap gambar | 1 |
| `connection` | SSH (russh) dan shell lokal (ConPTY) | 1 |
| `session_log` | Log sesi format Dart | 1 |
| `workspace` | Permukaan aksi tanpa UI (5.4) | 1 |
| `broadcast`, `snippets`, `import` | Command pane, snippets, impor sesi | 2 |
| `runbook` | Parser dan eksekusi notebook | 3 |
| `files`, `transfers` | SFTP, operasi file, antrean transfer | 4 |

Inti memiliki runtime tokio sendiri untuk jaringan. UI berhubungan dengan inti lewat pemanggilan
fungsi dan langganan event, tidak lewat state bersama.

### 5.3 Terminal

- Antarmuka `TerminalEngine` menyembunyikan ghostty-vt. Tidak ada tipe ghostty-vt yang keluar
  dari modul `terminal`.
- Tiap sesi terminal punya satu thread sendiri yang memiliki mesin terminalnya. Thread itu
  menerima pesan (byte dari SSH/PTY, input tombol, mouse, paste, resize, scroll, seleksi) dan
  menerbitkan bingkai: baris berisi potongan teks bergaya, kursor, seleksi, posisi scrollbar.
- UI menggambar dari bingkai terakhir dan diberi tahu paling banyak sekali per frame layar.
  Tab yang tidak terlihat tetap diproses tapi tidak membangunkan UI.
- Antrean byte dibatasi: sumber dijeda di atas 1 MiB tertunda dan dilanjutkan di bawah
  256 KiB, sama dengan Dart. Penjadwal keluaran Dart (anggaran 6 ms per tick) tidak ditiru
  apa adanya; tujuannya, yaitu UI tetap responsif dan memori terbatas, dipenuhi oleh thread
  per sesi dan antrean terbatas ini.
- Tombol, mouse, dan paste diterjemahkan oleh penerjemah bawaan ghostty-vt.

### 5.4 Permukaan aksi tanpa UI

`workspace` menyediakan operasi yang dipakai UI sekarang dan scheduler/agent nanti:

- daftar sesi; buka sesi (SSH atau lokal) dan dapat pengenalnya; tutup sesi;
- kirim input ke satu atau banyak sesi;
- baca teks layar dan scrollback;
- ubah ukuran;
- berlangganan event: status koneksi, keluaran baru, sesi berakhir.

Pertanyaan yang butuh jawaban manusia (misalnya host key yang belum dikenal) dikirim lewat
antarmuka "penanya". UI mengisinya dengan dialog. Pemanggil tanpa UI mengisinya dengan
kebijakan sendiri; bawaannya menolak.

Tahap 2 sampai 4 menambah operasi di sini: kirim perintah dengan menunggu prompt, jalankan
runbook, transfer file.

### 5.5 Isi `nexus-app`

- Tiap bagian layar adalah komponen gpui sendiri (title bar, sidebar, dialog Sessions, dialog
  Properties, tampilan Nexus, strip tab, tampilan terminal, palette, menu konteks), bukan satu
  komponen besar.
- `gpui-component` dipakai untuk kolom teks, daftar virtual, scrollbar, popover, dan tooltip,
  lalu diberi gaya mengikuti Dart. Kalau sebuah komponennya tidak bisa dibuat sama dengan
  Dart, komponen itu ditulis sendiri.
- Tampilan terminal adalah elemen gpui khusus: latar sel, teks per potongan gaya, kursor
  blok, seleksi, dan karakter garis kotak (U+2500–259F) digambar sebagai geometri seperti
  di `packages/xterm` milik Dart.
- Palet warna menyimpan alfa dan warna turunan seperti `app_theme.dart`, karena tampilan Dart
  bergantung pada lapisan transparan warna utama dan warna teks.
- Ikon: Dart memakai Material Icons. Ikon yang dipakai dibundel sebagai SVG (lisensi
  Apache-2.0). Ikon tombol sidebar yang digambar sendiri di Dart digambar ulang sebagai path.
- Font: mengikuti nama keluarga yang dipakai Dart. Dart tidak membundel font, jadi wajah huruf
  yang sebenarnya tampil ditentukan dengan membandingkan dengan aplikasi Dart yang berjalan.

### 5.6 Kode yang ada

- Dipindah ke `nexus-core` lalu disamakan dengan Dart: `session_manager`, `session_models`,
  `ssh_client`, `ssh_log_service`, `settings_service`, `terminal_theme`.
- Dipindah apa adanya dan baru digarap di tahapnya: `playbook_parser`, `playbook_models`
  (Tahap 3); `file_explorer_service`, `file_explorer_models` (Tahap 4).
- Dihapus: seluruh `src/ui/`, `src/state/`, `ssh_tunnel_manager` (hanya pembukuan, tidak
  dipakai jalur Nexus di Dart), `terminal_session` berbasis `vt100`, dan dependensi `vt100`.

**Prasyarat sebelum apa pun dipindah atau dihapus:** pohon kerja saat ini berisi pekerjaan
yang belum di-commit (enam berkas berubah, dan `src/services/ssh_client.rs` yang belum pernah
di-commit). Semuanya harus di-commit dulu sebagai snapshot, supaya riwayat git benar-benar
menyimpannya. Pekerjaan Tahap 1 dilakukan di branch tersendiri, bukan di `master`.

## 6. Kecocokan data

Format mengikuti Dart persis. Sumber kebenarannya `settings_service.dart`,
`session_models.dart`, `session_manager_service.dart`, `crypto_vault_service.dart`,
`known_hosts_service.dart`, dan `app_paths.dart`.

- **`settings.yaml`:** kunci snake_case datar; ditulis dengan urutan, header, dan aturan kutip
  yang sama dengan `_saveSettings` Dart. Semua kunci Dart dibaca dan ditulis kembali, termasuk
  yang belum punya UI di Rust. Baris yang tidak dikenal dipertahankan.
- **`sessions.json`:** `version: 1`, `folders`, `sessions`; nama enum sama dengan Dart
  (`tunnelMode`: `multiplexed` | `legacyInteractive`); `modifiedAt` waktu lokal tanpa offset;
  id `sess_<mikrodetik>` dan `folder_<mikrodetik>`; `scrollbackLines` 5000 atau kosong dibaca
  10000; semua field Dart ada, termasuk `sshMacs`, `customSshOptions`, `webEnabled`, `webUrl`.
- **Kredensial:** `enc:v1:<iv>:<ciphertext>`, AES-256-CBC/PKCS7, kunci dari
  `crypto_vault_service.dart`. Format lama base64(XOR 0x5A) tetap bisa dibaca.
- **`known_hosts.json`:** `{version, hosts:[{host, port, keyType, fingerprint, addedAt}]}`.
- **Aturan keselamatan:**
  - Tidak pernah menyimpan saat memuat.
  - Semua penulisan lewat file sementara lalu rename.
  - Kalau sebuah file gagal dibaca, file itu tidak ditimpa; aplikasi menampilkan galat dan
    tidak menyimpan ke file tersebut sampai masalahnya diperbaiki.

**Lokasi folder data — diputuskan pemilik proyek:** `%USERPROFILE%\.nexus_fx-rs`, terpisah
dari folder Dart (`%USERPROFILE%\.nexus_fx`), dengan struktur yang sama. Saat pertama
dijalankan dan folder itu belum ada, isinya disalin dari `.nexus_fx` (`sessions.json`,
`known_hosts.json`, `snippets.json`, `config\settings.yaml`). Folder Dart hanya dibaca, tidak
pernah ditulis. Setelah itu kedua aplikasi tidak saling menyinkronkan. Lokasinya ditentukan
di satu tempat (`paths`).

Log dan runbook tetap di `<Documents>\NexusFX` seperti Dart, karena tiap berkas log sesi
bernama unik per waktu. Log aplikasi Rust memakai nama berkas sendiri supaya tidak bercampur
dengan `app.log` Dart.

## 7. Tahap 1: yang dibangun

Rincian ukuran, warna, dan jarak diambil dari berkas Dart yang disebut di tiap bagian. Angka
di bawah hanya penanda; kalau berbeda dengan source Dart, source Dart yang benar.

### 7.1 Kerangka aplikasi

Sumber: `main.dart`, `screens/main_screen.dart`, `theme/app_theme.dart`,
`widgets/window_caption_buttons.dart`, `window_drag_area.dart`, `sidebar_icon.dart`,
`styled_tabs.dart`, `draggable_dialog.dart`, `command_palette.dart`, `palette_widgets.dart`.

- Jendela 1280×780, minimum 800×500, tanpa title bar bawaan; seret untuk memindah, klik ganda
  untuk maksimal/pulih.
- Title bar 38 px: ikon dan judul, tombol Session Manager, tombol Settings, tombol sidebar
  kiri, tombol caption (fullscreen, minimize, maximize/restore, close) dengan hover dan
  tooltip.
- Sidebar kiri: tersembunyi saat mulai; butir Nexus dan File Explorer; lebar bisa diseret
  (bawaan 170, mode ringkas 50), tersimpan di `left_sidebar_width`; navigasi keyboard.
- Badan: kartu ber-radius 8 dengan sorotan saat aktif; halaman tetap hidup saat berpindah.
- 13 tema dengan nilai warna persis seperti Dart, termasuk tema terang dan warna turunan.
- Dialog yang bisa diseret (`DraggableDialog`) dan menu popup tanpa animasi.
- Command palette (Ctrl+Shift+P) dan quick connect (Ctrl+Space): pencarian substring tanpa
  membedakan huruf besar-kecil. Isi Tahap 1: semua sesi, Open Sessions Manager, Toggle Split
  View, dan "Set Theme" untuk 13 tema.
- Shortcut global Tahap 1: Ctrl+B, Ctrl+Shift+X, Ctrl+Shift+E, Ctrl+Space, Ctrl+Shift+P,
  Alt+S, Ctrl+0, Alt+1 sampai Alt+4, Alt+Kiri/Kanan, F11, Ctrl+Q (dengan konfirmasi), dan
  tombol navigasi sidebar. Shortcut global tidak berlaku selama dialog modal terbuka.
- Alur mulai: muat settings, sesi (membuat sesi LOCAL bila kosong), known hosts; tampilkan
  jendela; buka dialog Sessions bila `show_session_dialog_at_startup` aktif.
- Halaman File Explorer dan Settings pada Tahap 1 menampilkan keterangan jujur bahwa
  halamannya belum dibangun, tanpa kontrol tiruan.

### 7.2 Dialog Sessions dan Properties

Sumber: `screens/sessions_screen.dart`, `widgets/session_properties_dialog.dart`,
`widgets/host_key_dialog.dart`, `widgets/fuzzy_searchable_dropdown.dart`.

- Dialog Sessions lengkap: toolbar (New Session, New Folder, Cut, Copy, Duplicate, Paste,
  Delete, Properties, kolom cari), remah folder, tabel delapan kolom, baris `..`, footer
  (kotak centang startup, Connect, Close).
- Klik, klik ganda, seret baris ke folder; menu konteks untuk folder, sesi, dan area kosong;
  seluruh tombol keyboard dialog; pencarian langsung lintas folder.
- Clipboard internal satu butir dengan penamaan salinan seperti Dart; hapus selalu minta
  konfirmasi dan mengembalikan sesi yang bergantung pada jump host terhapus ke Direct.
- Dialog Properties dengan lima kategori dan semua field Dart: Connection, Authentication,
  Tunneling (Jump Host), Appearance, Logging; validasinya; tombol OK, Connect, Cancel.
- **Field yang di Dart hanya disimpan — diputuskan pemilik proyek: tampilkan dan simpan
  seperti Dart, tanpa efek saat berjalan.** Ini berlaku untuk "Reconnect automatically"
  beserta Interval dan Limit, Tunnel Mode, Custom Font Size, dan Login Scripts. Menghidupkan
  auto-reconnect dan font per sesi adalah pengembangan setelah paritas, bukan bagian tahap
  ini. "Enable Web" dan Web URL disimpan di Tahap 1; efeknya (lencana WEB, buka URL) datang
  di Tahap 2.
- Dropdown fuzzy dengan aturan skor Dart.
- Dialog host key: kunci baru (Cancel, Connect once, Trust & connect) dan kunci berubah
  (Replace key & connect, Cancel connection).

### 7.3 Tab Nexus

Sumber: `screens/nexus_screen*.dart`, `widgets/ssh_tab_view.dart`,
`controllers/terminal_tab_controller.dart`, `theme/terminal_theme_helper.dart`,
`packages/xterm` (painter dan `box_drawing.dart`).

- Strip tab 36 px dengan tiga gaya (`nexus_tab_style`: pill, classic, attached), titik status,
  tombol tutup, tombol "+" yang membuka quick connect, tombol split, dan "Close All".
- Tab: buka, pilih, tutup, duplikat dengan klik ganda (`<nama> #N`), menu konteks (Duplicate
  Tab, Close Tab, Close Other Tabs, Close All Tabs dengan konfirmasi, Copy Session Log Path).
- Shortcut tab: Ctrl+Tab, Ctrl+T, Ctrl+PageDown (berikutnya); dengan Shift atau Ctrl+PageUp
  (sebelumnya); Ctrl+W; Alt+1 sampai Alt+9; Alt+H.
- Split 50/50 dengan pembagi 1 px; mematikan split menggabungkan tab kanan ke kiri.
- Tampilan kosong untuk panel kiri dan panel split.
- Terminal:
  - gambar: warna depan/belakang, tebal, miring, garis bawah, redup, terbalik, coret,
    karakter lebar, garis kotak; kursor blok terisi saat fokus dan bergaris tepi saat tidak,
    tanpa kedip, selalu tampil;
  - lima tema terminal dan pilihan font dari settings; ukuran 8–36, tinggi baris 0,8–2,0;
  - scrollback per sesi (bawaan 10000 baris), scrollbar 8 px, roda mouse, menempel di bawah;
  - seleksi dengan seret dan klik ganda kata; aturan salin/tempel Dart (Ctrl+C menyalin bila
    ada seleksi, selain itu mengirim ^C; Ctrl+Shift+C; Ctrl+V, Ctrl+Shift+V, Shift+Insert;
    Alt+Insert; Ctrl+A);
  - zoom per tab (Ctrl+=, Ctrl+-, Ctrl+0, Ctrl+Shift+roda);
  - menu konteks: Copy, Paste, Paste the selection, Select All, Clear Buffer, Save Output to
    File, Copy Session Log Path, Zoom In, Zoom Out, Reset Zoom;
  - ukuran kolom/baris dihitung dari ukuran tampilan; shell lokal di-resize langsung, SSH
    dengan jeda 800 ms.
- Koneksi dan putus: konek saat tab dibuat; spanduk galat dengan Retry dan Close Tab bila
  gagal sebelum tersambung; blok "Session stopped" di terminal bila putus setelah tersambung
  (Enter menutup tab, R memulai ulang di tab yang sama); pengaturan tutup-otomatis.

### 7.4 Mesin koneksi

Sumber: `services/ssh_service.dart`, `ssh_connection_direct.dart`, `ssh_algorithm_helper.dart`,
`ssh_key_loader.dart`, `local_pty.dart`, `windows_conpty.dart`, `ssh_log_service.dart`.

- SSH langsung: batas waktu TCP 10 detik, keepalive 15 detik, PTY `xterm-256color`, coba
  `fallbackHost` bila gagal.
- Satu jump host lewat direct-tcpip: jump host kustom atau sesi yang ada (sesi terakhir dalam
  rantai), dengan host cadangan.
- Autentikasi: kata sandi, keyboard-interactive (menjawab dengan kata sandi), kunci privat
  PEM/OpenSSH dengan passphrase. Berkas `.ppk` dan PKCS#8 ditolak dengan pesan yang sama
  seperti Dart.
- Urutan algoritma seperti Dart, termasuk `sshMacs` dan `customSshOptions` per sesi.
- Host key diperiksa sebelum autentikasi lewat `known_hosts`.
- Shell lokal lewat ConPTY: shell dari `local_shell` (dengan perluasan `%VAR%`), lalu
  PowerShell bawaan; pesan keluar proses seperti Dart.
- Log sesi: lokasi, nama berkas, pembersihan urutan CSI, penyangga 200 ms, dan penanganan
  galat tulis seperti Dart; aktif secara bawaan.

### 7.5 Yang sengaja berbeda dari Dart

| Hal | Dart | Rust | Alasan |
|---|---|---|---|
| Teks saat resize | tidak ditata ulang | ditata ulang | bawaan ghostty-vt dan lebih baik |
| Ukuran PTY awal SSH | selalu 120×40 sampai tampilan berubah ukuran | langsung ukuran tampilan | perilaku Dart adalah cacat |
| Butir menu untuk fitur tahap berikut | ada | belum ditampilkan sampai tahapnya | tidak boleh ada kontrol tanpa aksi |
| Animasi sonar | ada | titik polos | diminta pemilik proyek |
| MAC `hmac-md5`, `hmac-sha2-256-96`, `hmac-sha2-512-96` | ditawarkan | tidak ada di dropdown maupun daftar "auto" | russh 0.65 tidak mendukungnya; delapan sesi tersimpan hanya memakai `auto` dan `hmac-sha1` |

Yang sengaja **disamakan** walau terlihat ganjil: kursor selalu tampil; Enter di find menuju
hasil yang lebih lama; tidak ada deteksi tautan; pelaporan mouse ke aplikasi terbatas pada
klik dan roda; skrip login disimpan tapi **tidak dijalankan** (Dart tidak menjalankannya, dan
menjalankannya tiba-tiba di server produksi berisiko).

Yang dibuang dari Rust lama karena tidak ada di Dart: Ctrl+1 sampai Ctrl+9 untuk tab, F6,
Ctrl+,, dropdown skema warna dan tombol Browse kunci di Properties, model tunnel
`dedicated`/`dynamicPortForwarding`.

### 7.6 Ditunda ke tahap berikut

- **Tahap 2:** find bar; command pane dengan node picker, riwayat, snippets, dan penjaga
  perintah berbahaya; fullscreen sesi; seret tab untuk mengurutkan dan memindah antarpanel;
  layar Settings; dialog shortcut (F1); impor OpenSSH dan PuTTY; ekspor/impor JSON; jendela
  baru (Ctrl+Shift+N); Web URL.
- **Tahap 3:** sidebar runbook dan Ctrl+Shift+B.
- **Tahap 4:** File Explorer, "Open in File Explorer", status bar transfer, notifikasi.

## 8. Cara membuktikan selesai (Tahap 1)

- **Inti:** uji otomatis untuk format data (baca-tulis berkas contoh format Dart tanpa
  kehilangan field), brankas kredensial, known hosts, resolusi jump host, mesin terminal, dan
  shell lokal dari ujung ke ujung. Uji Dart yang relevan di `nexus_fx/test` dipindahkan.
- **SSH:** alur autentikasi, jump host, dan host key diuji otomatis terhadap server SSH uji.
  Percobaan ke server sungguhan dilakukan oleh pemilik proyek.
- **Tanpa UI:** satu program contoh yang membuka sesi lokal, mengirim perintah, dan membaca
  keluarannya hanya lewat `nexus-core`.
- **Tampilan:** tiap layar Tahap 1 dibandingkan berdampingan dengan aplikasi Dart yang
  berjalan pada ukuran jendela yang sama; perbedaan dicatat lalu diperbaiki atau dijelaskan.
  Penilai akhirnya pemilik proyek.
- **Build:** `cargo build --release` lolos dan binary-nya berjalan.

## 9. Diserahkan ke pembangun

- Susunan modul di dalam tiap crate dan penamaannya.
- Bentuk bingkai terminal dan cara UI diberi tahu.
- Per komponen: memakai `gpui-component` atau menulis sendiri, selama hasilnya sama dengan Dart.
- Pilihan server SSH uji.
- Cara mengambil tangkapan layar untuk perbandingan.
- Hal yang perlu dicek dengan menjalankan aplikasi Dart: wajah font yang benar-benar tampil,
  dan apakah Alt+1 sampai Alt+4 di halaman Nexus memicu aksi global sekaligus pindah tab.
  Rust mengikuti apa yang teramati.

## 10. Keputusan yang saya ambil sendiri

Belum dibahas dengan pemilik proyek dan bisa diubah:

1. Workspace dua crate, bukan satu crate dengan modul.
2. Satu thread per terminal, dengan bingkai yang diterbitkan ke UI.
3. Ikon Material dibundel sebagai SVG.
4. Hanya Windows.
5. Dua perbaikan atas Dart: reflow aktif, dan PTY SSH dibuka dengan ukuran tampilan.
6. Halaman File Explorer dan Settings pada Tahap 1 berupa keterangan, bukan kontrol.
7. Kode UI Rust lama dihapus, tidak dipertahankan berdampingan.
8. Log dan runbook tetap di `<Documents>\NexusFX`.
9. Tiga MAC yang tidak didukung russh dibuang dari pilihan. Risikonya: server yang hanya
    menerima salah satu dari ketiganya bisa tersambung dari Dart tapi gagal dari Rust.
