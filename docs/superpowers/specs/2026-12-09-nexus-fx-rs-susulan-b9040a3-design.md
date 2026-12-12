# NexusFX Rust: susulan ke Dart `b9040a3`

**Tanggal:** 2026-12-09
**Proyek:** `C:\Dev\projects\nexus_fx-rs` (Rust + gpui), branch `parity-sync-b9040a3`
**Acuan baru:** `C:\Dev\projects\nexus_fx` (Flutter/Dart), commit `b9040a3` (2026-12-08)
**Acuan lama:** commit `313ba7f` (2026-11-28), 73 commit sebelumnya

Dokumen ini melengkapi spec
`2026-11-28-nexus-fx-rs-parity-architecture-and-stage1-design.md`. Arsitektur, pembagian tahap,
dan aturan di spec itu tetap berlaku. Yang berubah hanya commit acuan dan hal-hal yang ditulis
di sini. Kalau dokumen ini dan spec lama berbeda, dokumen ini yang benar.

---

## 1. Maksud

Spec lama sengaja menunda "perubahan Dart setelah commit acuan" sebagai susulan. Sejak itu
backend dan GUI Dart berubah banyak: sesi sekarang disimpan sebagai berkas per sesi, ada tema
baru, bingkai dialog baru, overlay akhir sesi, status bar, pilih-banyak di dialog Sessions, dan
lain-lain. Pemilik proyek meminta perubahan itu dipindai lagi dan diterapkan ke versi Rust.

Susulan ini membawa semua perubahan Dart yang jatuh di wilayah yang **sudah dibangun** Tahap 1
(inti, kerangka aplikasi, dialog Sessions dan Properties, dialog host key, tab Nexus, terminal,
mesin koneksi). Perubahan di wilayah tahap berikut dicatat untuk tahapnya (bagian 8).

## 2. Sasaran, bukan sasaran, dan yang harus dihindari

### Sasaran

- Semua yang dibangun Tahap 1 tampil dan berperilaku seperti Dart pada `b9040a3`.
- Format data baru (`.nxsh`, `folder.nxfolder`, kunci settings baru, `webLinks`) dibaca dan
  ditulis persis seperti Dart.
- Data Rust yang sudah ada (`sessions.json` lama di folder data Rust) tetap terbaca dan bisa
  dipindah ke format baru tanpa kehilangan apa pun.

### Bukan sasaran

- Fitur tahap berikut yang ikut berubah di Dart (bagian 8). Kodenya tidak dibangun sekarang.
- Animasi geser sidebar, pudar batang pegangan, dan transisi tombol overlay (lihat 7.1).
- Semua bukan-sasaran spec lama tetap berlaku.

### Yang harus dihindari

- Menulis ke data Dart. Ini sekarang mencakup folder sesi Dart
  (`<Documents>\NexusFX\Sessions` atau folder di `sessions_folder` milik Dart), bukan hanya
  `%USERPROFILE%\.nexus_fx`.
- Menimpa berkas sesi yang diubah program lain, atau menghapus berkas yang tidak dikenal.
- Kontrol palsu (aturan spec lama): butir yang fiturnya belum ada tidak ditampilkan.
- Kehilangan data di tengah susulan: tiap langkah harus tetap membaca data yang ditulis langkah
  sebelumnya maupun data lama.

## 3. Batasan

Batasan spec lama tetap (Rust 1.99, gpui-pre 0.3.10, gpui-component 0.8.1, ghostty-vt 0.9.0,
hanya Windows). Tambahan yang sudah diperiksa di source gpui 0.3.10:

- Tidak ada efek blur latar. Overlay akhir sesi hanya bisa memakai lapisan gelap.
- Ada `prompt_for_new_path` (dialog Save As bawaan Windows). Daftar jenis berkas tidak bisa
  diisi dari pemanggil.
- Ada `with_animation`, tapi susulan ini tidak memakainya (7.1).

## 4. Cara yang dipertimbangkan

**Cakupan**

- **A. Semua perubahan di wilayah Tahap 1, inti dulu lalu UI. Dipilih.** Inti dikerjakan lebih
  dulu karena UI baru bergantung padanya (penyimpanan berkas, info akhir sesi, ganti berkas
  log). Tiap langkah dipindahkan dari source Dart `b9040a3` berikut ujinya.
- B. Backend saja sekarang, GUI nanti. Ditolak: permintaannya backend dan GUI, dan dialog
  Sessions tanpa pesan penyimpanan baru akan menyembunyikan galat simpan.
- C. Mengulang rencana Tahap 1 dari awal terhadap commit baru. Ditolak: sebagian besar kode
  Tahap 1 masih benar; yang berubah bisa ditunjuk satu per satu.

**Letak folder sesi Rust**

- A. Berbagi folder dengan Dart (`<Documents>\NexusFX\Sessions`). Sesi langsung sama di kedua
  aplikasi. Tapi versi Rust yang masih dikembangkan jadi menulis berkas sesi sungguhan (berisi
  kredensial, tersinkron OneDrive), dan ini bertentangan dengan keputusan pemilik di spec lama:
  folder Dart hanya dibaca dan "kedua aplikasi tidak saling menyinkronkan".
- **B. Folder sendiri di folder data Rust, disalin dari Dart saat pertama dijalankan. Dipilih**
  karena mengikuti keputusan pemilik tadi dan tidak bisa merusak data Dart. Berbagi folder
  tetap bisa dipilih sendiri lewat `sessions_folder` di settings Rust (satu baris).
- C. Membaca folder Dart tapi tidak pernah menulis. Ditolak: dialog Sessions jadi penuh tombol
  yang tidak bisa menyimpan, dan Dart tidak punya mode seperti itu.

Pilihan B adalah keputusan saya atas nama pemilik (bagian 11, nomor 1). Letaknya ditentukan di
satu fungsi di `paths`, jadi mengubahnya ke A adalah perubahan kecil.

## 5. Perubahan inti (`nexus-core`)

Sumber kebenaran: berkas Dart yang disebut di tiap bagian, pada commit `b9040a3`. Teks pesan,
nama kunci, urutan kunci, dan batas nilai diambil dari sana, bukan dari dokumen ini.

### 5.1 Sesi sebagai berkas

Sumber: `docs/nxsh-format.md`, `services/nxsh/nxsh_format.dart`, `services/nxsh/nxsh_store.dart`,
`services/session_manager_service.dart`, `services/app_paths.dart`, `main.dart`.

- **Format.** Satu berkas JSON `.nxsh` per sesi; direktori adalah folder; deskripsi folder di
  `folder.nxfolder`. Nama berkas adalah nama sesi; `name` dan `parentId` tidak ditulis ke
  berkas. Kunci yang tidak dikenal dipertahankan. Rahasia (`password`, `privateKeyPassphrase`,
  `customJumpPassword`) ditulis `enc:v1:...`; rahasia berteks polos dari program lain
  diterima; rahasia `enc:v1:` yang tidak bisa dibuka disimpan apa adanya ("terkunci") dan
  ditulis kembali selama pengguna tidak mengetik nilai baru.
- **Aturan nama.** `file_name_problem` dan `safe_file_name` seperti Dart (karakter terlarang,
  titik/spasi di akhir, nama cadangan Windows).
- **Penyimpan (`NxshStore`).** Mengingat apa yang dibacanya. Saat menyimpan hanya menulis
  berkas yang isinya berubah (dibandingkan lewat tanda-isi yang tidak bergantung pada IV
  enkripsi). Berkas yang berubah di luar aplikasi sejak dibaca tidak ditimpa dan dilaporkan.
  Ganti nama dan pindah lewat rename (termasuk ganti huruf besar-kecil). Hanya menghapus
  berkas dan direktori yang dikenalnya; direktori yang masih berisi berkas asing dibiarkan.
  Id ganda diselesaikan seperti Dart (nama berkas terpendek yang memegang id). Berkas yang
  tidak terbaca didaftar dan dibiarkan.
- **Pengelola sesi.** `SessionManager` mendapat cara buka baru yang meniru `openStorage` Dart:
  folder dipakai kalau sudah berisi sesi; kalau belum dan `sessions.json` lama ada, berkas
  lama yang dipakai dan jumlah sesinya dicatat sebagai "menunggu dipindah"; kalau keduanya
  tidak ada, sesi LOCAL dibuat di folder. Tambahan: `reload`, `storage_warning` (tiga pesan
  Dart) dan `mark_warning_seen`, `name_problem`, `migrate_to_folder` (penanda `.migrating`,
  periksa ulang dengan membaca kembali, ganti nama berkas lama menjadi `.migrated`, batal
  hanya menghapus yang dibuatnya sendiri).
- **Galat simpan.** Di mode folder, kalau ada berkas yang dilewati atau gagal ditulis,
  pengelola memuat ulang dari disk (memori sama dengan disk), mengisi `storage_warning`, dan
  mengembalikan `Err(SessionsError::Storage(pesan))`. Pemanggil tanpa UI jadi tahu
  perubahannya tidak tersimpan; dialog Sessions menampilkan baris peringatan seperti Dart.
- **Fitur pengelola baru.** `sessions_in_folder`, `summarize_credential_change`,
  `change_credentials` (username dan/atau kata sandi untuk sesi SSH di satu folder, dengan
  atau tanpa subfolder; login jump host tidak disentuh), `delete_sessions` (hapus banyak,
  lalu sesi yang bergantung pada yang benar-benar terhapus dikembalikan ke Direct), dan
  `delete_folder` yang mempertahankan folder dari sesi yang gagal dihapus.
- **Pembacaan sinkron.** Seperti pemanggilan pengelola sesi lain di Rust, memuat dan memuat
  ulang folder berjalan langsung saat dipanggil. Folder sesi di drive yang lambat akan
  menahan dialog selama dibaca (Dart membacanya asinkron). Dicatat sebagai batas yang diketahui.

### 5.2 Letak data dan impor pertama

Sumber: `services/app_paths.dart`, `services/settings_service.dart`.

- Folder sesi bawaan Rust: `%USERPROFILE%\.nexus_fx-rs\Sessions`. `sessions_folder` di settings
  Rust menggantinya bila diisi. Berkas lama: `%USERPROFILE%\.nexus_fx-rs\sessions.json`.
- Impor pertama (folder data Rust belum ada) tetap menyalin `known_hosts.json`,
  `snippets.json`, dan `config\settings.yaml`. Untuk sesi:
  - kalau Dart sudah memakai folder sesi (folder di `sessions_folder` Dart, atau
    `<Documents>\NexusFX\Sessions`, berisi `.nxsh`) dan tidak sedang di tengah migrasi
    (`sessions.json.migrating`), seluruh pohon folder itu disalin (`.nxsh`, `folder.nxfolder`,
    dan direktorinya) ke folder sesi Rust;
  - selain itu `sessions.json` Dart disalin seperti sekarang, dan versi Rust sendiri yang
    menawarkan pemindahan ke berkas.
- `sessions_folder` di salinan settings dikosongkan, supaya versi Rust tidak diam-diam menulis
  ke folder sesi Dart.
- Folder sesi Dart hanya dibaca. Impor tidak memakai pemuat folder biasa (pemuat itu
  menyelesaikan ganti nama yang terputus, artinya menulis); berkas `.nxsh.renaming` ikut
  disalin dan diselesaikan di salinan Rust.
- Folder sesi Dart yang ada tetapi tidak bisa dibaca (bukan folder, drive tidak terhubung,
  tidak bisa didaftar) menggagalkan impor dengan alasannya, dan impor ditawarkan ulang seperti
  kegagalan impor lain. Folder yang memang belum ada berarti Dart belum punya folder sesi.
- Folder data Rust yang sudah ada tidak diimpor ulang (aturan lama). Di instalasi seperti itu
  `sessions.json` Rust yang lama tetap dipakai sampai pengguna menyetujui pemindahan.
- Folder data Rust yang sudah ada tetapi belum bertanda selesai impor (aturan lama: hanya yang
  belum ada yang disalin): sesi hanya diimpor kalau di sana belum ada `sessions.json` maupun
  `Sessions`. Pohon folder disalin ke nama sementara dan baru diberi nama `Sessions` setelah
  lengkap, supaya salinan yang gagal atau terputus tidak pernah dianggap sebagai folder sesi.
  `sessions_folder` hanya dikosongkan di berkas settings yang disalin saat itu.

### 5.3 Model sesi dan settings

Sumber: `models/session_models.dart`, `models/web_link.dart`, `services/settings_service.dart`,
`theme/app_theme.dart`.

- `webUrl` menjadi daftar `webLinks` (`{name, url}`). Baca: `webLinks` bila ada, kalau tidak
  `webUrl` lama menjadi satu tautan bernama "Web". Tulis: `webLinks`, lalu `webUrl` berisi URL
  tautan pertama bila daftar tidak kosong (supaya versi lama tetap bisa membaca).
  `normalize_web_url` dipindahkan untuk validasi; pembukaan tautan dan tunnel ikut Tahap 2.
- Kunci settings baru, di posisi tulis yang sama dengan Dart: `nexus_tab_width` (0 = Auto atau
  salah satu dari 140, 160, 180, 200, 240, 280; bawaan 200), `sessions_folder`,
  `status_bar_font_size` (10–18, bawaan 11,5).
- Empat tema baru dengan urutan enum Dart: Dark 2026 (bawaan baru), Light 2026, Light Modern,
  Dark Modern. Bawaan `nexus_terminal_theme_mode` menjadi `followAppTheme`.

### 5.4 Akhir sesi dan kegagalan konek

Sumber: `models/session_end_info.dart`, `services/ssh_service.dart`,
`services/ssh_connection_direct.dart`.

- `ConnectionStatus::Stopped` membawa info akhir sesi: jenis (keluar, sinyal, koneksi putus),
  kode, alasan, waktu; judul dan lencana seperti Dart. Alasan putus memakai kata-kata
  `describeConnectionError`.
- `ConnectionStatus::Failed` membawa pesan kegagalan seperti `connectFailure` Dart (baris-baris
  merah dari percobaan konek, atau "Could not connect to <host>.").
- Shell lokal yang keluar tidak lagi mencetak `[Process terminated with code N]`.
- SSH: status keluar mengakhiri sesi 500 ms kemudian walau kanal belum ditutup; koneksi putus
  mencetak baris merah `Connection to <host> port <port>: <alasan>`.
- Blok "Session stopped" tidak lagi ditulis ke terminal; penggantinya overlay (6.5). Baris
  restart memakai teks Dart yang baru (menampilkan kursor kembali).

### 5.5 Log sesi, pemberitahuan, dan simpan keluaran

Sumber: `services/ssh_service.dart`, `services/ssh_log_service.dart`, `widgets/ssh_tab_view.dart`.

- `Workspace::change_log_file` (pindah ke berkas lain atau mulai mencatat; baris `[LOG]` di
  berkas lama dan baru seperti Dart; mengembalikan "sudah berkas itu" tanpa berbuat apa-apa),
  `Workspace::stop_logging` (baris `[LOG] ... logging stopped`; tetap berhenti setelah
  restart). Berkas yang dipilih tetap dipakai setelah restart.
- `Workspace::write_notice`: pemberitahuan satu baris di terminal. Di layar utama, baris
  pemberitahuan menggantikan baris prompt dan prompt digambar ulang di bawahnya dengan kolom
  kursor yang sama; di layar alternatif tidak menulis apa-apa.
- Simpan keluaran ke berkas yang dipilih pengguna (teks diambil sebelum dialog dibuka; nama
  usulan dan folder awal seperti Dart; nama tanpa ekstensi diberi `.log`).
- `send_command` membawa terminal kembali ke prompt (bawah buffer), seperti
  `requestRevealPrompt`.

### 5.6 Keluar cepat

Sumber: `screens/main_screen.dart` (`_quitNow`).

Keluar (tombol tutup maupun Ctrl+Q setelah konfirmasi): jendela hilang dulu, log sesi
di-flush paling lama 1 detik, lalu proses berakhir.

### 5.7 Susulan `5be9145`: huruf dan scroll terminal (ditambahkan 2026-12-11)

Sesudah dokumen ini ditulis, Dart maju sampai `eec7d17`. Yang masuk lingkup sekarang hanya
empat kunci settings untuk terminal, dengan nama, urutan tulis, dan batas seperti Dart:
`nexus_terminal_font_weight` (100–900, bawaan 400), `nexus_terminal_font_weight_bold`
(100–900, bawaan 700), `nexus_terminal_cell_width` (0,8–1,5, bawaan 1),
`nexus_terminal_scroll_speed` (0,25–4, bawaan 1). Kecepatan scroll hanya berlaku saat layar
alternatif dipakai (program layar penuh), seperti Dart. Selebihnya dicatat di bagian 8.

## 6. Perubahan aplikasi (`nexus-app`)

### 6.1 Tema, dialog, tombol, menu

Sumber: `theme/app_theme.dart`, `widgets/app_dialog.dart`, `widgets/file_explorer_dialog_shell.dart`,
`widgets/file_explorer_message_dialogs.dart` (`_TerminalButton`), `widgets/palette_widgets.dart`.

- Palet empat tema baru; terang/gelap ditentukan per palet (dua tema terang baru).
- Bingkai `AppDialog`: kartu radius 10 bergaris tepi, kepala berikon, pembatas, isi, kaki
  dengan tombol rata kanan. `app_confirm` (ikon, pesan, rincian, tombol konfirmasi biasa atau
  bahaya, fokus awal seperti Dart) menggantikan dialog konfirmasi gaya Material 3.
- Tombol dialog bersama (radius 6; terpilih, hover, fokus, nonaktif seperti Dart) dan dekorasi
  kolom isian bersama.
- Menu: tema terang memakai warna permukaan tema, tema gelap warna tetap; baris tanpa sorotan
  membulat; kolom shortcut terpisah; butir bahaya berwarna galat.

### 6.2 Kerangka

Sumber: `screens/main_screen.dart`, `widgets/sidebar_resize_handle.dart`,
`widgets/sliding_side_panel.dart`.

- Title bar: merek (ikon dan judul) menjadi tombol yang membuka dialog Sessions. Tombol
  Session Manager, tombol Settings, dan pembatasnya dihapus.
- Sidebar: butir Settings di bagian bawah (bukan bagian navigasi atas/bawah; Alt+4 tetap);
  tampilan butir baru (garis tepi di semua keadaan, hover, terpilih, fokus).
- Pegangan ubah-lebar bersama: batang aksen muncul setelah jeda saat hover dan langsung saat
  diseret; titik pegangan muncul saat pointer bergerak dan hilang setelah diam; klik ganda
  seperti sekarang.
- Halaman hanya menyusut selebar sidebar saat sidebar terbuka penuh. Bingkai badan: tanpa
  garis sorot aksen dan tanpa pendar; halaman Nexus menggambar bingkainya sendiri.
- Konfirmasi keluar dan Close All memakai `app_confirm`.

### 6.3 Dialog host key

Sumber: `widgets/host_key_dialog.dart`. Dialog memakai `AppDialog` (judul, ikon, lebar 520,
mode bahaya saat kunci berubah) dengan tombol dan fokus awal seperti Dart.

### 6.4 Strip tab

Sumber: `screens/nexus_screen_tab_strip.dart`, `widgets/styled_tabs.dart`.

Lebar tab tetap dari `nexus_tab_width` (menyempit sampai 110 bila sesak; 0 = selebar isi);
label satu baris dengan elipsis; tombol tutup di tepi kanan; tampilan hover baru untuk tiga
gaya; tombol "+" di luar daerah gulir.

### 6.5 Overlay akhir sesi

Sumber: `widgets/session_end_overlay.dart`, `widgets/ssh_tab_view.dart`.

- Saat sesi berakhir setelah tersambung, atau konek gagal: lapisan gelap di atas terminal
  dengan tombol Restart (berlabel Reconnect bila koneksi putus) dan Close Tab; bila konek
  gagal, kotak galat berjudul "Login failed" atau "Connection failed" berisi pesannya.
- Pilihan awal: Close Tab setelah sesi berakhir, Restart setelah konek gagal. Enter, Enter
  numpad, dan Spasi menjalankan pilihan; Kiri/Kanan/Tab memindah pilihan; hover memilih.
  Tombol R (tanpa Ctrl, Alt, Shift) tetap memulai ulang, seperti sebelumnya.
- Kursor terminal tidak digambar selama overlay tampil.
- Spanduk merah lama hanya tersisa untuk putus sebelum pernah tersambung tanpa pesan gagal.

### 6.6 Status bar Nexus

Sumber: `widgets/nexus_status_bar.dart`, `screens/nexus_screen_view.dart`.

Baris di bawah area terminal saat ada koneksi: titik dan label keadaan, sasaran
(`Local Shell` atau `user@host:port[ via jump]`), lencana Log dengan tooltip jalur berkas, dan
`UTF-8`; ukuran mengikuti `status_bar_font_size`; butir disembunyikan menurut lebar seperti
Dart. Yang belum ditampilkan: lihat 7.1.

### 6.7 Menu terminal dan tab

Sumber: `widgets/ssh_tab_view.dart`, `screens/nexus_screen_tabs.dart`.

- "Save Output to File..." membuka dialog Save As.
- Baru: "Change Log File..." atau "Start Logging to File...", dan "Stop Logging".
- Hasil semua aksi berkas dilaporkan sebagai baris `✔` hijau atau `✖` merah di terminal
  (`write_notice`) dengan teks Dart; toast untuk aksi-aksi ini dihapus.
- "Copy Session Log Path" hanya menyalin; tidak lagi membuka Windows Explorer.
- Tempel (semua cara) membawa tampilan ke prompt.

### 6.8 Dialog Sessions

Sumber: `screens/sessions_screen.dart`, `widgets/change_credentials_dialog.dart`.

- Memuat ulang dari disk saat dibuka; baris peringatan penyimpanan di antara remah dan tabel.
- Pilih-banyak: Ctrl+klik, Shift+klik, Shift+Atas/Bawah, Ctrl+A; konek banyak (bertanya di
  atas 10); hapus banyak dengan teks Dart; butir satu-sesi dinonaktifkan dan seret dimatikan
  saat pilih-banyak.
- Menu konteks dengan kolom shortcut dan butir baru "Change Credentials..."; dialog Change
  Credentials lengkap (pilih pengguna, username baru, kata sandi baru, sertakan subfolder,
  ringkasan, Apply nonaktif bila tidak ada yang berubah).
- Dialog folder memakai `AppDialog`; nama yang bermasalah ditampilkan sebagai galat dan dialog
  tetap terbuka. Tombol kaki memakai tombol dialog bersama.

### 6.9 Dialog Properties

Sumber: `widgets/session_properties_dialog.dart`.

Kolom Web URL diganti baris-baris tautan web (nama, URL, hapus, "Add link") dengan validasi
Dart; nama sesi diperiksa dengan `name_problem`; radius kartu 10; tombol OK, Connect, Cancel
memakai tombol dialog bersama.

### 6.10 Mulai aplikasi

Sumber: `screens/main_screen.dart`, `main.dart`.

Kalau ada sesi yang menunggu dipindah, sebelum dialog Sessions awal muncul pertanyaan "Move
sessions to files?" (Move / Not now) dengan teks Dart; kegagalan ditampilkan dan
`sessions.json` lama tetap dipakai.

## 7. Yang berbeda dari Dart

### 7.1 Sengaja berbeda

| Hal | Dart | Rust | Alasan |
|---|---|---|---|
| Folder sesi bawaan | `<Documents>\NexusFX\Sessions` | `%USERPROFILE%\.nexus_fx-rs\Sessions` | data Rust terpisah (keputusan pemilik di spec lama) |
| Latar overlay akhir sesi | blur dan gelap | gelap saja | gpui tidak punya blur latar |
| Sidebar buka/tutup | geser dan pudar 180 ms | langsung | aturan Tahap 1: tanpa animasi; sama dengan Dart saat "reduce motion" |
| Batang pegangan, tombol overlay | pudar 200 ms, transisi 120 ms | langsung (jeda hover 100 ms tetap) | sama |
| Dialog Save As | daftar jenis "Log Files" dan "All Files" | tanpa daftar jenis | API gpui tidak menerimanya |
| Status bar: Broadcast, Tunnels | ada | belum ditampilkan | fiturnya Tahap 2 |
| Status bar: klik lencana Log | membuka di File Explorer | hanya tooltip | File Explorer Tahap 4 |
| Copy Session Log Path | menyalin dan menampilkan di File Explorer aplikasi | menyalin | File Explorer Tahap 4 |
| Membaca folder sesi | asinkron | sinkron | pola pengelola sesi Rust; lihat 5.1 |

Perbedaan lama di spec 7.5 tetap berlaku.

**Ditambahkan selama pengerjaan (2026-12-12).** Semuanya dipilih karena lebih aman bagi berkas
pengguna, atau karena fitur pasangannya belum ada. Daftar per layar ada di buku besar visual
(`docs/superpowers/plans/2026-12-09-sync-b9040a3-visual-ledger.md`, bagian "Differs because").

- **Penyimpan berkas sesi.**
  - Ganti nama tidak pernah menimpa berkas yang bukan milik sesi itu (Dart menimpanya); ganti
    nama itu gagal dan dilaporkan.
  - Nama berkas yang bukan Unicode sah dibiarkan: tidak diganti nama, ditulis, atau dihapus.
  - Galat saat memeriksa sebuah nama (selain "tidak ada") dianggap "nama sudah dipakai".
  - Direktori yang dihapus dari luar tidak dibuat ulang diam-diam; simpannya gagal dan dilaporkan.
  - Rahasia "terkunci" baru dilepas setelah berkasnya benar-benar tertulis.
- **Pengelola sesi.**
  - Kalau simpan gagal dan folder tidak bisa dibaca ulang, pengelola menjadi hanya-baca sampai
    muat ulang berhasil (Dart terus menerima perubahan yang tidak bisa disimpannya).
  - Simpan `sessions.json` lama yang gagal mengembalikan isi memori ke isi disk (Dart menyimpan
    perubahan itu di memori).
  - Penanda `.migrating` mendapat baris kedua berisi nama berkas lama setelah dipindah. Penanda
    hanya dianggap "pemindahan terputus" selama berkas lama masih ada dan berkas bernama itu
    belum ada; penanda yang basi dihapus saat membuka.
  - Setelah berkas lama berganti nama menjadi `.migrated`, gagal menghapus penanda diabaikan
    (Dart membatalkan pemindahan).
  - Pemindahan yang gagal dan tidak bisa menghapus kembali salah satu berkas yang ditulisnya
    (misalnya sedang dibuka program lain) membiarkan penanda `.migrating` di tempatnya. Start
    berikutnya tetap memakai `sessions.json` dan menawarkan pemindahan lagi, yang mengambil
    berkas tertinggal itu sebagai miliknya. Dart menghapus penandanya, sehingga folder yang
    terisi sebagian itu dipakai diam-diam dan sesi lainnya tidak terlihat lagi.
  - Folder sesi yang tidak bisa didaftar dianggap "sudah berisi sesi" saat hendak memindah
    (Dart menganggapnya kosong), dan galat baca folder dilaporkan lebih dulu.
  - Hapus banyak sesi yang mendapati foldernya hilang tidak mengubah sesi lain ke Direct.
- **Impor pertama.**
  - Penanda `.migrating` Dart hanya dihitung bersama `sessions.json` Dart.
  - Folder sesi Dart tetap diambil walau `%USERPROFILE%\.nexus_fx` tidak ada.
  - Satu `.nxsh.renaming` saja sudah dihitung sebagai "folder berisi sesi".
  - Settings salinan ditulis ulang bila `sessions_folder` di dalamnya dieja tidak biasa.
- **Sesi dan log.**
  - Setelah jump host gagal, hanya baris merah jump host yang dicatat (Dart menambah baris
    `Connection to <target> via <jump> failed: ...`).
  - Setelah log gagal ditulis, Restart tidak membuka lagi berkas log pilihan pengguna (Dart
    membukanya lagi).
- **Aplikasi.**
  - Empat pengaturan huruf dan scroll terminal (5.7) belum punya kontrol; diubah lewat
    `settings.yaml` sampai layar Settings ada (Tahap 2).
  - Label kolom isian dialog ada di atas kolomnya (Dart: label mengambang di dalam kolom).
  - Setelah hapus banyak sesi, baris pertama terpilih (Dart: tidak ada yang terpilih).
  - Ganti kredensial: bila folder menolak sebagian berkas, toast hanya menghitung sesi yang
    benar-benar berubah (Dart menghitung semua yang direncanakan). Bila folder tidak bisa dibaca
    lagi setelah simpan gagal, tidak ada yang dihitung berubah.
  - Pesan galat di overlay akhir sesi tidak bisa diseleksi dan tidak bisa digulir.
  - Pemindahan sesi ke berkas berjalan di thread UI (Dart: I/O asinkron).
  - Keluar: jendela dihapus dan aplikasi berakhir karena jendela terakhirnya hilang, lalu `main`
    memberi log sesi paling lama 1 detik (Dart menyembunyikan jendela lalu memanggil `exit`).
  - Tab belum bisa diseret (di luar rencana ini).

### 7.2 Tidak bisa diperiksa tanpa layar

Pekerja otomatis tidak punya layar. Semua perbandingan tampilan berdampingan dengan aplikasi
Dart dicatat di buku besar visual sebagai "to check" untuk pemilik proyek.

## 8. Dicatat untuk tahap berikut (tidak dibangun sekarang)

- **Tahap 2:** lencana WEB dan menu tautan di command palette, pembuka tautan, tunnel web,
  proxy SOCKS5, Edge ber-proxy; kontrol baru di layar Settings (lebar tab, folder sesi, ukuran
  huruf status bar, daftar tema); perubahan command pane; tombol Broadcast dan jumlah tunnel
  di status bar; impor sesi ke penyimpanan berkas.
- **Tahap 3:** semua perubahan Notebook (gambar, sisip gambar, markdown).
- **Tahap 4:** semua perubahan File Explorer; "tampilkan log di File Explorer"; menu konteks
  dan tema dialog File Explorer.
- **Dari `b9040a3`..`eec7d17` (dicek 2026-12-11):**
  - Tahap 2: `ui_zoom` dan `interface_font` (sekarang hanya dipertahankan saat menyimpan),
    kontrol layar Settings untuk zoom, tebal huruf, tinggi baris, lebar sel, kecepatan scroll,
    dan font antarmuka.
    (Pembaruan 2026-12-12: layar Settings dan `interface_font` sudah dibangun, lihat
    `2026-12-12-nexus-fx-rs-layar-settings-design.md`; `ui_zoom` dibangun di `parity-ui-zoom`,
    lihat `2026-12-12-nexus-fx-rs-ui-zoom-design.md`.)
  - Tahap 2/3: perbaikan Broadcast (`4b709a3`): menunggu tab yang masih konek, "All nodes" dan
    "None".
  - Tahap 4: terminal CLI di File Explorer, geser pembatas pane, buka folder di pane lain,
    folder awal shell lokal.
- **Perlu dicek di aplikasi Rust:** perbaikan bunyi bel Windows pada shortcut Alt (`f1d6908`)
  khusus runner Flutter; periksa apakah aplikasi gpui berbunyi pada Alt+huruf.

## 9. Cara membuktikan selesai

- **Inti:** uji Dart yang relevan dipindahkan: `nxsh_format_test`, `nxsh_store_load_test`,
  `nxsh_store_save_test`, `nxsh_safety_test`, `session_manager_folder_test`,
  `session_manager_service_test` (bagian yang berubah), `session_models_test`,
  `sessions_folder_setting_test`, `status_bar_font_size_setting_test`, `default_theme_test`,
  `ssh_change_log_file_test`, `ssh_write_notice_test`, `ssh_session_end_e2e_test`. Vektor uji
  enkripsi dari `docs/nxsh-format.md` lolos. Semua uji di folder sementara.
- **Aplikasi:** aturan yang bisa dinyatakan tanpa gpui diuji sebagai fungsi biasa (pilih-banyak,
  lebar tab, pilihan overlay, butir status bar, ringkasan ganti kredensial, validasi tautan
  web); alur dialog diuji dengan `TestAppContext` seperti Tahap 1B.
- **Data nyata:** tidak ada uji atau pekerja yang menulis ke `%USERPROFILE%\.nexus_fx`,
  `%USERPROFILE%\.nexus_fx-rs`, atau `<Documents>\NexusFX`.
- **Build:** `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo build --release`, dan `nexus-app.exe --smoke` lolos.
- **Tampilan:** buku besar visual diperbarui; penilai akhirnya pemilik proyek.

## 10. Diserahkan ke pembangun

- Susunan modul baru (mis. `sessions/nxsh/`), nama tipe, dan bentuk API selama aturan di atas
  terpenuhi.
- Cara `write_notice` mengambil dan menggambar ulang baris prompt di ghostty-vt. Kalau tanda
  baris-tersambung tidak tersedia, prompt dianggap satu baris dan itu dicatat.
- Cara menunda batang pegangan 100 ms dan menyembunyikan titik pegangan.
- Per komponen: memakai `gpui-component` atau menulis sendiri.

## 11. Keputusan yang saya ambil sendiri

Belum dibahas dengan pemilik proyek dan bisa diubah:

1. **Folder sesi Rust terpisah** (`%USERPROFILE%\.nexus_fx-rs\Sessions`), disalin dari Dart
   saat impor pertama; `sessions_folder` di salinan settings dikosongkan. Untuk berbagi folder
   dengan Dart, isi `sessions_folder` di `%USERPROFILE%\.nexus_fx-rs\config\settings.yaml`.
2. **Folder data Rust yang sudah ada tidak diimpor ulang.** Di mesin pemilik, folder data Rust
   berisi `sessions.json` salinan 2026-11-30, sedangkan Dart sudah pindah ke 35 berkas `.nxsh`.
   Versi Rust akan menawarkan pemindahan sesi lama itu. Untuk memakai sesi Dart yang sekarang:
   berbagi folder (nomor 1), atau hapus folder data Rust supaya impor pertama berjalan lagi.
3. **Tanpa animasi** untuk sidebar, batang pegangan, dan tombol overlay.
4. **Butir status bar untuk fitur Tahap 2 disembunyikan**, lencana Log tanpa aksi klik.
5. **Galat simpan mode folder dikembalikan sebagai `Err(Storage)`** setelah memuat ulang dari
   disk, supaya pemanggil tanpa UI tahu.
6. **Pembacaan folder sesi sinkron.**
7. **Pekerjaan di branch baru `parity-sync-b9040a3`** dari `parity-stage1`, di-commit per
   langkah, tidak di-push.
