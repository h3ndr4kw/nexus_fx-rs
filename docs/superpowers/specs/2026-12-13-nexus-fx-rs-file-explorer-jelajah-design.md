# NexusFX-rs: File Explorer, bagian 1 (Jelajah)

Tanggal: 2026-12-13. Acuan Dart: `nexus_fx` `eec7d17`. Branch: `parity-file-explorer-browse`
dari `master` (`5cdf40d`).

Singkatan berkas Dart: FEV = `lib/widgets/file_explorer_view.dart`, PC =
`lib/controllers/explorer_pane_controller.dart`, TC =
`lib/controllers/file_explorer_tabs_controller.dart`, M =
`lib/models/file_explorer_models.dart`, SVC = `lib/services/file_explorer_service.dart`,
RS = `lib/services/remote_session.dart`, MS = `lib/screens/main_screen.dart`.
Baca Dart hanya lewat `git -C C:/Dev/projects/nexus_fx show eec7d17:<path>`.

## 1. Tujuan

Halaman File Explorer di Rust, yang sekarang satu baris keterangan, menjadi pengelola berkas
dua pane seperti di Dart. Pemilik memutuskan (2026-12-12) pekerjaan dibagi empat dan
dikerjakan berurutan:

1. **Jelajah** (dokumen ini): tab, dua pane, lokal dan remote, navigasi, pilih, filter,
   urut, pemilih node, pengaturan tampilan, bantuan.
2. Operasi berkas: salin, pindah, hapus, ganti nama, berkas/folder baru, clipboard.
3. Transfer: unggah/unduh, antrean, jeda/batal, status bar transfer, notifikasi.
4. Lanjutan: edit/lihat berkas, bandingkan, gabung, kompres/ekstrak, terminal CLI di pane
   sebelah, "buka di pane sebelah", "Open in File Explorer" dari Sessions/Nexus.

**Syarat dari pemilik (2026-12-13):** perangkat F5 (shell login tmsh, tanpa SFTP) harus bisa
dijelajahi di bagian 1 dan berkasnya bisa diunduh di bagian 3. Jadi jalur cadangan lewat
perintah shell ikut dibangun sekarang.

Bukan tujuan bagian 1: semua yang ada di bagian 2 sampai 4. Anti-tujuan: kontrol yang tampil
tetapi tidak bekerja; menulis apa pun ke berkas lokal atau remote (bagian 1 hanya membaca).

## 2. Batasan

- `nexus-core` tidak bergantung pada gpui. Semua daftar berkas, koneksi, urut dan filter ada
  di core dan diuji otomatis; `nexus-app` hanya tampilan.
- Tes tidak menyentuh `%USERPROFILE%\.nexus_fx`, `%USERPROFILE%\.nexus_fx-rs`,
  `Documents\NexusFX`; pakai folder sementara dan server SSH uji dalam proses yang sudah ada.
- Tanpa animasi (aturan proyek): bilah aksen pembatas pane muncul langsung.
- Yang belum berfungsi tidak ditampilkan (aturan proyek).
- Teks disalin apa adanya dari Dart.

## 3. Pendekatan

1. **Lapisan berkas di `nexus-core` di atas koneksi SSH yang ada (dipilih).** Mesin
   `native/sftp_engine` milik Dart ternyata hanya untuk transfer: tidak punya daftar, stat,
   atau realpath. Dart mendaftar lewat `dartssh2`. Jadi daftar remote ditulis baru dengan
   `russh-sftp` 3.x di atas `connection/ssh.rs` (jump host, host cadangan, kunci, known
   hosts, dialog host key sudah ada di sana). Satu jalur koneksi untuk Nexus dan Explorer.
2. Memindah `sftp_engine` apa adanya dan menambah daftar di dalamnya: dua mesin koneksi
   dengan dua aturan host key. Ditolak; bagian transfernya dipakai di bagian 3 sebagai modul
   di atas koneksi yang sama.
3. Daftar berkas di `nexus-app`: tidak bisa diuji tanpa jendela. Ditolak.

## 4. Rancangan core (`crates/nexus-core/src/files/`)

### 4.1 Model (`files/model.rs`)

- `FileEntry { name: String, path: String, is_dir: bool, size: u64, modified: Option<i64>
  (detik epoch), modified_text: Option<String> }`. `modified_text` hanya diisi jalur shell
  (tiga kolom tanggal `ls` apa adanya) dan oleh kegagalan stat lokal (`Unknown`).
- Baris `..`: `name == ".."`, `is_dir`, `size 0`, `path` = induk. `is_parent()`.
- `format_size(u64) -> String` (M:164): `< 1024` → `"N B"`; lalu langkah 1024 dengan satu
  desimal dan satuan `KB`, `MB`, `GB` (tidak ada TB: `1500.0 GB`).
- `format_modified(i64 detik, zona lokal) -> String`: `"Mmm dD HH:mm"`, bulan Inggris tiga
  huruf, tanggal dipadankan dengan SPASI (`Oct  5 09:03`), jam 24, tanpa tahun.
- Teks kolom Modified: `..` → `–` (U+2013); folder → `format_modified` atau `–`; berkas →
  `format_modified`, atau `modified_text`, atau `-` (remote tanpa waktu), `Unknown` (stat
  lokal gagal). Kolom Size: `..` dan folder → `[DIR]`; berkas → `format_size`.
- `SortKey { Name, Size, Modified }` dengan label `Name`, `Size`, `Modified`.
- `sort_entries(&mut [FileEntry], key, descending)` (PC:50-75), urutan stabil:
  1. `..` pertama, selalu.
  2. Folder sebelum berkas, selalu (tidak dibalik oleh `descending`).
  3. Dalam kelompok: Name = nama huruf kecil dibandingkan per unit UTF-16 (bukan kolasi,
     bukan urutan numerik). Size = folder dianggap sama (0), berkas menurut ukuran.
     Modified = waktu kosong lebih kecil dari yang ada; selain itu menurut waktu.
  4. Seri diputus dengan nama huruf kecil.
  5. `descending` membalik seluruh perbandingan dalam kelompok, termasuk pemutus seri.
  Tes memakai fixture Dart (`test/controllers/explorer_pane_controller_test.dart`,
  `sortItems`): name naik `[.., lib, src, A.txt, b.txt, c.txt]`, turun
  `[.., src, lib, c.txt, b.txt, A.txt]`; size naik `[.., lib, src, b.txt, c.txt, A.txt]`,
  turun `[.., src, lib, A.txt, c.txt, b.txt]`; modified naik
  `[.., src, lib, A.txt, c.txt, b.txt]`, turun `[.., lib, src, b.txt, c.txt, A.txt]`.

### 4.2 Keadaan pane (`files/pane.rs`), tanpa I/O

`PaneState` memegang: `entries` (mentah), `shown` (indeks setelah filter dan urut), `cursor:
Option<usize>`, `anchor: Option<usize>`, `selected: BTreeSet<String>` (path), `filter:
String`, `filtering: bool`. Ini padanan `ExplorerPaneController`; tes Dart untuk grup
`filter`, `cursor`, `selection`, `focusIndex` dipindahkan satu per satu. Aturan:

- `apply_filter`: kueri di-trim dan dikecilkan; tidak kosong → hanya nama yang memuatnya
  (tanpa `..`); lalu urut; kursor ditarik ke `len-1`, atau `None` bila kosong. Kursor tidak
  dipindah ke hasil pertama. Pilihan (path) bertahan.
- `move_cursor(delta)`: tanpa kursor, delta positif mulai dari baris 0 dan negatif dari
  baris terakhir; lalu dijepit. Menghapus pilihan, `anchor = kursor`. Pane kosong: tidak
  berbuat apa-apa.
- `move_cursor_extending(delta)`: `anchor = anchor ?? (kursor ?? 0)`; kursor pindah
  (dijepit); pilihan menjadi seluruh rentang anchor..kursor, mengganti yang lama, tanpa `..`.
- `toggle_select(i)`: di luar rentang diabaikan; `..` tidak bisa dipilih; memindah kursor
  dan anchor ke `i`.
- `toggle_select_keeping_cursor(i)` (Ctrl+klik): bila belum ada pilihan dan kursor di baris
  lain yang bisa dipilih, baris kursor ikut terpilih; pada baris yang sudah terpilih hanya
  baris itu yang dilepas.
- `select_range_to(i)` (Shift+klik): dari anchor (atau kursor, atau 0) ke `i`, mengganti.
- `toggle_select_all`: memilih semua yang tampil kecuali `..`; bila semua sudah terpilih,
  mengosongkan; melengkapi pilihan sebagian.
- `clear_selection`: pilihan kosong, kursor dan anchor `None`.
- `focus_name(name)`: kursor ke baris bernama itu dan pilihan dihapus; nama tak ada
  diabaikan.
- Teks footer: `"{n} {noun}{s} selected"`, noun `folder` bila n>0 dan semuanya folder,
  selain itu `item`; `s` bila n != 1. Tanpa pilihan, baris kursor dihitung (0 bila kursor di
  `..` atau tidak ada). `"{N} item(s) total"` (`1 item total`), N tanpa `..`.

### 4.3 Daftar lokal (`files/local.rs`)

`list_local(path) -> Result<Vec<FileEntry>, FilesError>` di thread blocking:

- Folder tidak ada atau tidak terbaca → **galat** (keputusan 3 di bagian 8; Dart diam-diam
  menampilkan folder home).
- Tiap entri: `metadata` mengikuti tautan (seperti Dart, `followLinks: true`); tautan ke
  folder jadi folder; tautan rusak jadi berkas ukuran 0 dengan `modified_text = "Unknown"`.
  Nama dari komponen terakhir path apa adanya.
- Berkas tersembunyi tampil. Tidak ada daftar drive.
- `..` ditambahkan bila ada induk yang berbeda (`C:\` dan `/` tidak punya).
- Folder awal: `USERPROFILE`, lalu `HOME`, lalu direktori kerja (`default_local_dir`).
- Induk lokal: `Path::parent`; di akar drive tidak berbuat apa-apa.
- `crumbs(path, windows_local) -> Vec<(label, path)>` (`lib/utils/path_crumbs.dart`):
  Windows lokal memecah pada `\` dan `/`; akar `C:` dengan path `C:\`, berikutnya disambung
  `\`. POSIX: `/` lalu kumulatif. UNC tidak diberi perlakuan khusus (seperti Dart).
- `validate_typed_path(text, windows_local, remote)`: Windows lokal harus cocok
  `^([A-Za-z]:[\\/]|\\\\)`, galat `Use an absolute path, e.g. C:\Users or \\server\share.`;
  selain itu harus diawali `/` (remote juga `~`), galat
  `Use an absolute path starting with /.`. Hasil di-trim; keberadaan tidak diperiksa.

### 4.4 Sasaran dan koneksi remote (`files/remote.rs`)

- `NodeTarget`: `Local`, atau `Ssh { label, session_id: Option<String>, spec: SshSpec }`.
  Dari sesi tersimpan: `SshSpec::from_route(resolve(profile))` yang sudah ada, label = nama
  sesi. Rantai jump melingkar atau sesi jump hilang → koneksi langsung (seperti pemilih
  Dart). SSH kustom: label `SSH (<host>)`, port bawaan 22, user bawaan `root`, tanpa kunci
  dan tanpa jump.
- `same_target`: dua lokal sama; selain itu host, port, username, session_id harus sama.
- `RemoteLink`: satu koneksi SSH terautentikasi untuk penjelajahan. Dibuat lewat fungsi
  koneksi `connection/ssh.rs` yang dipecah supaya bisa dipakai tanpa terminal (langkah
  refactor di rencana): urutan autentikasi, jump host, host cadangan, algoritma, dan
  pemeriksaan host key lewat `HostKeyPrompter` sama dengan tab Nexus. Host key tak dikenal
  memunculkan dialog yang sama; ditolak → koneksi gagal dan kata sandi tidak dikirim.
- Batas waktu: konek TCP dan pembukaan tunnel 15 detik tiap langkah (sudah ada di ssh.rs
  atau ditambahkan di jalur ini); inisialisasi SFTP 10 detik; satu daftar folder 30 detik
  (Dart tidak punya batas; keputusan 7).
- Cache koneksi di `Workspace`: kunci `host|port|username|session_id`. Koneksi hidup dipakai
  ulang oleh semua tab dan pane; yang mati dibuang dan dibuat ulang saat dipakai. Dua
  permintaan bersamaan untuk kunci yang sama menunggu satu koneksi (Dart membuat dua).
  `forget_remote(target)` untuk Retry dan untuk kredensial yang diubah.
- Semua koneksi explorer ditutup saat aplikasi keluar (ikut `close_all_and_flush`).

### 4.5 Daftar remote dan jalur shell (F5)

Urutan saat koneksi baru dibuat:

1. **Uji shell** (RS:`detectTmshShell`): jalankan `echo __NEXUS_SHELL_OK__` di kanal exec.
   tmsh bila keluaran tidak memuat penanda DAN cocok `^\s*Syntax Error:` (multibaris). Uji
   gagal dijalankan → dianggap bukan tmsh. Hasil disimpan di koneksi.
2. Bukan tmsh → buka subsistem SFTP (10 detik). Gagal → koneksi tetap dipakai tanpa SFTP.
3. tmsh → SFTP tidak dicoba.

Dart mencoba SFTP dulu dan baru menguji shell saat perintah pertama; di sini uji lebih dulu
supaya F5 tidak menunggu 10 detik tiap koneksi (keputusan 8).

`list_remote(link, dir)`:

- Normalisasi: trim; tambah `/` di depan bila tidak ada; buang `/` di akhir bila panjang
  > 1.
- **Dengan SFTP:** `read_dir`; lewati `.` dan `..`; `is_dir` dari atribut (tautan tidak
  diikuti, seperti Dart); `size` atau 0; `modified` dari mtime; path `dir/name` (`/name` di
  akar).
- **SFTP gagal untuk folder ini, atau koneksi tanpa SFTP:** jalur shell, `ls -la "<dir>"`.
  Dart jatuh ke `ls` untuk galat SFTP apa pun dan itu dipertahankan (server dengan SFTP
  terbatas), tetapi dengan dua perbaikan (keputusan 4): stdout dan stderr dipisah, dan
  status keluar bukan 0 menjadi galat berisi baris pertama stderr (atau galat SFTP semula
  bila ada). Dart mengurai teks galat `ls` sebagai baris berkas.
- Mengurai `ls -la` (SVC:340-377): tiap baris di-trim dan dipecah pada spasi berurutan;
  kurang dari 9 bagian dilewati; `is_dir = bagian[0]` diawali `d`; `size = bagian[4]` atau
  0; nama = bagian ke-9 dan seterusnya disambung satu spasi (nama tautan tetap memuat
  `-> sasaran`, seperti Dart); `modified_text = "b5 b6 b7"`; `.` dan `..` dilewati.
- **Menjalankan perintah** (RS:`run`): bukan tmsh → exec biasa. tmsh → lebih dulu
  `ensure_shell_access` sekali per koneksi: `run util bash -c "echo __NEXUS_SHELL_OK__"`
  dengan batas 20 detik; tanpa penanda → galat
  `Bash access denied on this node: the tmsh user is not allowed to run "run util bash" (<baris pertama atau "no output">). File transfer needs bash or SFTP access.`
  Lalu perintah dikirim sebagai `run util bash -c "echo <base64 perintah> | base64 -d | bash"`;
  keluaran yang cocok `Syntax Error:` → galat
  `tmsh shell rejected "run util bash" (bash access required): <baris pertama>`.
- Setelah itu: urut folder dulu lalu nama; `..` di depan bila `dir != "/"`, induk = sampai
  `/` terakhir (atau `/`).
- Folder awal remote: `/home` apa adanya (keputusan 2). Induk remote: potong di `/` terakhir.
- Lompatan FE (`feHostname`) dan tipe node lama (NM, OAM, FE) tidak dibuat (keputusan 6).

### 4.6 Permukaan `Workspace`

- `explorer_nodes() -> Vec<NodeTarget>`: `Local` lalu tiap sesi berprotokol SSH menurut
  urutan pengelola sesi.
- `async list(target, path) -> Result<Vec<FileEntry>, FilesError>`: lokal atau remote
  (menyambung bila perlu).
- `forget_remote(&target)`.
- `FilesError` membawa teks yang tampil di layar; tidak pernah memuat kata sandi.

### 4.7 Pengaturan

Tujuh kunci `file_explorer_*` sudah dibaca dan ditulis core sebagai teks. Ditambah pembaca
bertipe dengan aturan Dart: density `compact|standard|large` (tanpa peduli huruf besar,
bawaan `standard`); font `monospace|sansSerif` (bawaan `monospace`); ikon `smart|classic`;
status bar `detailed|minimal`; sort key `name|size|modified` (persis); sort descending.
Nilai tak dikenal → bawaan. `file_explorer_archive_format` tidak disentuh (bagian 4).

## 5. Rancangan tampilan (`crates/nexus-app/src/explorer/`)

Warna memakai token palet yang sudah ada dengan nama Dart di bawah. Font `mono` = keluarga
monospace aplikasi; `fontFamily` = monospace atau font antarmuka menurut pengaturan.
Kepadatan: compact = baris 22, huruf 11,5, ikon 14; standard = 28 / 13 / 18; large = 34 /
15 / 22.

### 5.1 Halaman dan tab (MS:1433-1570, TC)

- Kolom: strip tab setinggi 38, lalu tampilan tab aktif. Semua tab tetap hidup (keadaan
  bertahan saat pindah tab atau halaman); hilang saat tab ditutup atau aplikasi keluar.
  Tidak ada yang disimpan ke disk per tab.
- Strip tab memakai gaya dan lebar tab yang sama dengan halaman Nexus (`nexus_tab_style`,
  `nexus_tab_width`; komponen `nexus/tab_strip.rs` dipakai ulang atau diekstrak).
  Tab: ikon 13 (`cloud_outlined` bila sasaran kanan remote, selain itu `computer_rounded`;
  aktif: statusWarning untuk remote, accentPrimary untuk lokal; tak aktif: textSecondary
  alfa 0,7), label 12, tombol tutup dengan tooltip `Close Tab (Ctrl+W)`.
- Label: `Local Explorer` atau `SFTP: <label>`, mengikuti sasaran kanan. Keanehan Dart yang
  ditiru: mengganti node pane KIRI juga mengubah sasaran kanan milik tab (label ikut).
- "+" (34x38, ikon `add` 18, tooltip `New File Explorer Tab (Ctrl+T)`) dan `Ctrl+T`:
  membuka pemilih node dengan sasaran saat ini = lokal. Pilihan menjadi pane KANAN, kiri
  selalu lokal, dua pane menyala, pane aktif = kanan bila remote. Batal: tidak ada tab baru.
- `Close All` di kanan strip bila tab lebih dari satu (tooltip
  `Close all File Explorer tabs`).
- Menu klik kanan tab: `New Tab` (Ctrl+T), `Close Tab` (Ctrl+W), `Close Other Tabs` (mati
  bila hanya satu), pemisah, `Close All Tabs` (merah).
- Awal: satu tab lokal. Menutup tab terakhir menggantinya dengan tab lokal baru.
- Pintasan halaman: `Ctrl+T`, `Ctrl+W`, `Ctrl+Tab` / `Ctrl+Shift+Tab` (melingkar; satu tab
  tidak berbuat apa-apa). `Ctrl+Space` di halaman ini milik pemilih node, bukan palet
  quick-connect.

### 5.2 Tampilan tab (FEV)

Kolom: area pane, lalu status bar bawah. Latar `background`.

**Pane ganda** (FEV:2548): `total = lebar - 5`; `min = min(420, total/2)`; `kiri =
(total * share).clamp(min, total-min)`; pegangan 5 px; kanan sisanya. `share` awal 0,5,
tidak disimpan. Menggeser: akumulator mulai dari lebar kiri, ditambah dx tanpa dijepit;
`share = akumulator.clamp(min, total-min) / total`. Klik ganda pegangan → 0,5. Pegangan:
garis 1,5 px `borderSubtle` di tengah; saat hover atau digeser, bilah `accentPrimary` alfa
0,5 selebar 5 px, margin vertikal 3, radius 2,5 (langsung, tanpa jeda dan tanpa pudar);
kursor ubah-lebar-kolom. Pane tunggal: hanya pane kiri.

**Pane** (FEV:2624), padding h8 v6, kolom: header, jarak 6, bilah filter (bila menyaring),
kepala tabel, garis 1 px `borderSubtle`, badan, footer. Klik di mana pun pada pane
menjadikannya aktif. Aksen pane: `primaryColor` untuk lokal, `successColor` untuk remote.

**Header** (FEV:2928), tinggi kontrol 30, radius 6, isi `bgSurface`, tepi `inputOutline`:

1. Bilah path (melar, min 84): padding kiri 10; tepi aksen alfa 0,4 bila pane aktif. Ikon
   16 (`storage_rounded` lokal, `cloud_outlined` remote; aksen bila aktif, selain itu
   textMuted), jarak 6, breadcrumb, tombol ikon `edit_outlined` 14 (28x28, tooltip
   `Type a path`).
   Breadcrumb: gulir mendatar dengan ujung terdalam tetap terlihat; tiap remah padding h3
   v4, huruf 12 `fontFamily`; remah terakhir tebal dan textPrimary hanya bila pane aktif;
   pemisah `/` 12 textMuted (tidak ada sebelum remah ke-2 bila remah pertama `/`). Klik
   remah: aktifkan pane dan muat path itu bila berbeda.
2. Jarak 6. Pemilih sumber (tooltip `Change source (local or SSH host)`): lebar maks
   `max(40, lebar pane - 84 - 90 - 24)`, padding h8, tepi aksen alfa 0,4; ikon 14 aksen,
   jarak 6, teks mono 11 w600 textPrimary satu baris elipsis, `arrow_drop_down` 16
   textMuted. Teks: remote `SFTP: <label>`; lokal Windows dengan path berhuruf drive
   `Local Drive (C)`; selain itu `Local`.
3. Jarak 6. Refresh 30x30 (ikon `refresh` 16, tooltip `Refresh`).

Tombol "buka di pane sebelah" dan "CLI" tidak dibuat (bagian 4).

**Dialog ketik path:** judul `CHANGE DIRECTORY`, label `Enter absolute path:`, nilai awal
path saat ini, validasi 4.3, kerangka dialog bersama.

**Bilah filter** (FEV:3119): margin bawah 6, padding h8 v2, isi `bgSurfaceSecondary`,
radius 2, tepi 1 px `successColor`. `Filter: ` mono 12 tebal successColor; kolom teks mono
12 tanpa tepi, petunjuk `Type to filter... [Esc to clear, Enter to open]` mono 11
textMuted; tombol `close` 14, tooltip `Clear filter [Esc]`. Menyaring pada tiap ketikan.

**Kepala tabel** (FEV:3183): padding L4 T6 R4 B4; ruang kosong `22 + ikon + 6`; `Name`
melar rata kiri; Size lebar 80 (large 95) rata kanan; Modified 110 (large 130) rata kanan.
Label mono, huruf `ukuran-1`, w600; `primaryColor` bila kolom urut aktif, selain itu
textMuted. Kolom aktif diberi panah 12 (`arrow_upward` naik, `arrow_downward` turun) jarak
4: setelah label untuk Name, sebelum label untuk kolom rata kanan. Tooltip: aktif
`Sorted by {key}, ascending|descending. Click to reverse.`, tak aktif `Sort by {key}`
(key huruf kecil). Klik: kolom baru mulai naik; kolom yang sama membalik arah; pesan status
`Sorted by {key}, {ascending|descending}.`; pengaturan disimpan (global: semua pane di
semua tab ikut); kursor tetap di butir yang sama.

**Baris** (FEV:3261-3490), tinggi = tinggi baris kepadatan, tepi bawah 1 px `borderSubtle`
alfa 0,45, padding h4:

- Sel tanda lebar 22: `[*]` bila terpilih, selain itu kosong; `fontFamily`, `ukuran-1`,
  tebal, successColor. Klik = `toggle_select`.
- Ikon (padding kanan 6), ukuran ikon kepadatan.
- Nama melar, elipsis, `fontFamily`, ukuran kepadatan; tebal bila baris kursor di pane
  aktif.
- Size dan Modified: mono `ukuran-1`, rata kanan.
- Keadaan: terpilih → isi `successColor` alfa 0,16 (tema terang 0,10) di atas `background`,
  nama dan kolom successColor. Baris kursor di pane aktif dan tidak terpilih → isi
  `primaryColor` alfa 0,16 (terang 0,08), nama dan kolom primaryColor. Selain itu: tanpa
  isi; nama textPrimary (folder) atau textColor (berkas), kolom textMuted. `..`: nama
  primaryColor. Kursor tidak ditandai di pane tak aktif. Tanpa efek hover.
- Ikon: `..` → `arrow_upward` primaryColor. Folder → `folder_rounded` warningColor.
  Terpilih → successColor. Berkas: tema `classic` → `insert_drive_file_outlined` textColor;
  tema `smart` menurut ekstensi huruf kecil (teks setelah titik terakhir; `.gitignore` →
  `gitignore`):

  | Ekstensi | Ikon | Warna |
  |---|---|---|
  | dart py js ts html css c cpp h go rs java kt php rb sql | code_rounded | adaptif 0xFF56B6C2 |
  | sh bash zsh ps1 bat cmd | terminal_rounded | successColor |
  | yaml yml json xml toml ini conf cfg env properties | tune_rounded | warningColor |
  | gitignore gitattributes lock | lock_outline | textMuted |
  | zip tar gz tgz 7z rar bz2 xz | archive_outlined | adaptif 0xFFD19A66 |
  | png jpg jpeg gif svg ico webp bmp | image_outlined | adaptif 0xFFC678DD |
  | txt md markdown doc docx pdf rtf | description_outlined | primaryColor |
  | log out err | article_outlined | errorColor |
  | pcap pcapng cap | network_check_rounded | successColor |
  | exe dll so dylib bin msi apk | settings_applications_outlined | successColor |
  | pem crt cer key pub pfx p12 | key_rounded | warningColor |
  | lainnya | insert_drive_file_outlined | textColor |

  "Adaptif" memakai aturan warna adaptif yang sudah ada di palet; bila belum ada untuk
  warna ini, dibaca dari `lib/theme/app_theme.dart` saat membangun.
- Daftar kosong (juga filter tanpa hasil): `(Empty folder)` mono 12 textMuted di tengah.
- Daftar digambar hanya untuk baris yang terlihat (folder bisa berisi puluhan ribu entri).

**Badan pane, urutan prioritas** memuat > galat > daftar:

- Memuat (hanya bila daftar masih kosong; selain itu daftar lama tetap tampil): ikon `sync`
  20 primaryColor, jarak 8, `Connecting to {label}...` mono 12 tebal primaryColor, jarak 4,
  path mono 10 textMuted. Label lokal: `Local Filesystem`.
- Galat: padding 24; ikon `error_outline_rounded` 36 errorColor, jarak 12, teks galat mono
  12 errorColor di tengah, jarak 16, tombol `Retry` (ikon `refresh` 14, mono 11, isi
  bgSurface, teks textPrimary): melupakan koneksi lalu memuat ulang. Untuk sasaran remote
  juga `Edit Credentials` (ikon `key` 14, isi primaryColor): dialog `Credentials for
  {label}` dengan Username dan Password, tombol `Cancel` / `Connect`; hasilnya hanya
  mengganti sasaran pane, tidak disimpan ke sesi.

**Footer** (FEV:3584): padding T6 L4 R4, tepi atas 1 px borderSubtle. Ikon 13
(`check_circle_outline` primaryColor bila ada pilihan, selain itu `radio_button_unchecked`
textMuted), jarak 6, teks pilihan mono 11 (primaryColor bila ada), `  |  ` mono 11
borderSubtle, teks total melar elipsis mono 11 textMuted, dan untuk remote
`Server: {label}`.

**Status bar bawah** (FEV:3668): isi bgSurfaceSecondary, tepi atas 1 px, padding h12 v6.
Titik 8x8 (successColor; errorColor bila pesan terakhir galat), jarak 8, teks mono 11
elipsis, jarak 8, tiga tombol 28x28 ikon 16:

- `Toggle Dual Pane [Ctrl+d]`: `view_column` saat ganda (terisi: primaryColor alfa 0,14,
  ikon primaryColor), `view_agenda` saat tunggal.
- `Appearance & Font Settings [Ctrl+Shift+S]`: `tune_rounded`.
- `Help (Shortcuts) [F1/?]`: `help_outline`.

Pesan kembali ke keadaan diam setelah 4 detik (galat 8 detik); pesan baru membatalkan
pewaktu lama. Diam, gaya `detailed`: `{label pane aktif}  ·  {N} item(s)`, ditambah
`  ·  {k} selected` dan `  ·  {ukuran}` bila ada pilihan (ukuran hanya bila total byte
berkas terpilih > 0). Gaya `minimal`: `Ready`. Pesan: `Connecting to {label}...`,
`Connected to {label}` (hijau), `Error loading path: {e}` (merah),
`Sorted by {key}, {arah}.`

### 5.3 Papan ketik dan mouse (FEV:1932-2190)

Berlaku pada pane aktif. "Sekali" = tidak ikut ulang-otomatis.

Saat bilah filter terbuka: `Esc` (sekali) menutup filter (mengosongkan teks, fokus ke
daftar). Bila kolom filter berfokus: `Enter` membuka butir kursor, panah atas/bawah
menggerakkan kursor, tombol lain masuk ke kolom teks.

| Tombol | Kerja |
|---|---|
| `Tab` (sekali) | Pindah pane aktif (juga saat pane tunggal, seperti Dart) |
| `Ctrl+H` / `Ctrl+L` | Pane kiri / kanan |
| `F2`, `Ctrl+Space` | Pemilih node untuk pane aktif |
| `Ctrl+D` | Pane ganda / tunggal |
| `Ctrl+=`, `Ctrl++`, `Ctrl+-` (juga numpad) | Kepadatan naik / turun satu tingkat, berhenti di ujung, disimpan |
| `Ctrl+Shift+S` | Dialog pengaturan tampilan |
| `Ctrl+A` | Pilih semua / kosongkan |
| `/` | Buka filter |
| `Space` (sekali) | Tandai baris kursor; kursor tidak maju |
| `Up`/`k`, `Down`/`j` | Kursor -1 / +1; dengan Shift memperluas pilihan |
| `PageUp` / `PageDown` | -10 / +10 baris (tetap 10); Shift memperluas |
| `Home` / `End` | Baris pertama / terakhir; Shift memperluas |
| `Enter`, `Right`, `l` | Buka butir kursor |
| `Backspace`, `Left`, `h` | Folder induk |
| `F1`, `?` | Dialog bantuan |
| `Esc` | Bila ada pilihan atau kursor: kosongkan keduanya; selain itu tidak berbuat apa-apa |
| `q` | Seperti `Esc`; bila tidak ada yang dikosongkan: tab lebih dari satu → tutup tab ini; satu tab → pindah ke halaman Nexus |

- Membuka folder: path = path butir, kursor 0, pilihan kosong, filter dikosongkan dan
  ditutup, lalu muat. Muat gagal: path tetap berubah dan layar galat tampil.
- Membuka berkas: belum berbuat apa-apa (bagian 4).
- Folder induk: kursor 0 (tidak kembali ke folder asal), pilihan kosong, teks filter tetap.
- Setelah tiap gerak kursor, baris kursor digulir sampai tepat terlihat (tanpa animasi).
- Mouse: klik baris mengaktifkan pane; klik kedua pada baris yang sama dalam 500 ms membuka
  butir (diperiksa sebelum pengubah, seperti Dart); `Ctrl+klik` =
  `toggle_select_keeping_cursor`; `Shift+klik` = rentang; klik biasa = kursor dan anchor ke
  baris, pilihan kosong. Klik di area kosong di bawah baris terakhir: pilihan dan kursor
  kosong. Roda mouse menggerakkan KURSOR: `dy>0` → `ceil(dy/80)` dijepit 1..5, `dy<0` →
  `floor(dy/80)` dijepit -5..-1; dengan Shift memperluas pilihan.
- Menu klik kanan, hanya butir yang sudah bekerja. Baris: `Mark` / `Unmark` (Space),
  `Refresh`; untuk folder juga `Open` (Enter). Area: `Refresh`, `Select All` (Ctrl+A),
  `Filter` (/), `Go to Path...`, `Parent Folder` (Backspace), `Switch Node...` (F2),
  `Single Pane` / `Dual Pane` (Ctrl+D). `Select All` dan `Filter` mati bila tidak ada entri
  selain `..`. Klik kanan baris: pane aktif; bila baris tidak terpilih, pilihan dikosongkan
  dan kursor pindah ke baris itu. Klik kanan area: pilihan dan kursor kosong.

### 5.4 Pemilih node (`file_explorer_node_picker_dialog.dart`)

Memakai rangka palet yang sudah ada (`palette/view.rs`; diekstrak seperlunya): kartu lebar
620, margin atas 60, badan maks 380, radius 10. Kolom cari berpetunjuk `Search nodes...`.

- Isi: `Local Filesystem` lalu tiap sesi SSH. Baris setinggi 53: ikon dalam kotak 32x32,
  judul 13 w600, subjudul 11, lencana di kanan.
  Lokal: ikon `computer`, subjudul `Browse this computer`, lencana `LOCAL`. Sesi SSH: ikon
  `cloud_queue`, subjudul `Host: <host> · User: <user>`, lencana `SSH`. Lencana `ACTIVE`
  (sebelum lencana tipe) bila tipe dan host sama dengan sasaran saat ini. Tombol ikon kunci
  14 (tooltip `Edit Credentials for <label>`) pada baris SSH.
- Filter: memuat pada label ATAU host, tanpa peduli huruf besar; mengetik mengembalikan
  indeks ke 0. Kosong: `No node matches '<q>'.` baris baru
  `Clear the filter or connect a custom SSH node below.` Tanpa sesi SSH dan tanpa filter:
  `No saved SSH sessions yet. Add one in Sessions, or connect a custom node below.`
- Papan ketik: atas/bawah dijepit (tidak melingkar), Enter memilih, Esc batal. Indeks awal
  0.
- Kaki: `Connect Custom SSH Node...` (ikon `add_link`) dan `Cancel`.
- Dialog kredensial: judul `Credentials: <label>`, lebar 420; Username, Password (dengan
  tombol lihat); `Cancel`, `Save & Select`. Hanya mengubah sasaran yang dikembalikan.
- Dialog SSH kustom: judul `CONNECT CUSTOM SSH`, lebar 420; Host/IP, Port (lebar 90, bawaan
  `22`, tak sah → 22), Username (bawaan `root`), Password; `Cancel`, `Connect`; host kosong
  → `Enter a host or IP address.`
- Setelah memilih: pane diatur ulang (koneksi pane dilepas, daftar dan filter kosong, path
  = folder awal lokal atau `/home`, kursor 0), status `Connecting to {label}...`, label tab
  diperbarui, dan setelah muat tanpa galat `Connected to {label}`.

### 5.5 Dialog pengaturan tampilan (`file_explorer_settings_dialog.dart`)

Judul `Explorer Appearance & Font Settings`, ikon `tune`, lebar 600; kaki
`Ctrl +/- to zoom  ·  Changes are saved automatically` dan tombol `Close`; `Esc` atau `q`
menutup. Tiap pilihan langsung disimpan. Bagian (kelompok radio berbentuk ubin):

| Bagian | Pilihan (subjudul) | Kunci |
|---|---|---|
| DENSITY & SIZE | Compact / Standard / Large (`<baris>px · font <huruf> · icon <ikon>px`) | `file_explorer_density` |
| FONT FAMILY | Monospace (Terminal): fixed-width; Sans-Serif (Modern): system font | `file_explorer_font_family` |
| ICON THEME | Smart Extension Icons: color-coded by extension; Classic Folder & File: uniform icons | `file_explorer_icon_theme` |
| STATUS BAR | Detailed: pane summary and F1 hint; Minimal: status dot and "Ready" | `file_explorer_status_bar` |
| LIVE PREVIEW | dua baris contoh (`my_project_folder`; `server_config.yaml`, `4.2 KB`, `Oct 21 00:04`) dengan pengaturan saat ini | tidak ada |

Bagian COMPRESS FORMAT tidak ditampilkan (bagian 4). Ukuran ubin dan teks subjudul dibaca
dari berkas Dart saat membangun.

### 5.6 Dialog bantuan

Judul `Keyboard Shortcuts`, lebar 620, kaki `Press Enter or Esc to close`; juga tertutup
oleh Space dan `q`. Dua kolom keping tombol (lebar 110) dan keterangan. Hanya baris yang
sudah bekerja, dengan teks Dart: `Tab` Switch Pane; `Ctrl+h/l` Focus Left/Right; `Ctrl+t`
New Tab; `Ctrl+w` Close Tab; `Ctrl+Tab` Next Tab; `j/k` Move Down/Up; `Space`
Select/Unselect | `Ctrl+d` Dual Pane; `Ctrl+Shift+S` Appearance/Font; `Ctrl +/-` Zoom In /
Out; `/` Filter List; `Ctrl+Space` Browse Dest/Target; `q` Exit Explorer (Esc only clears
selection).

## 6. Diserahkan ke pembangun

- Pembagian berkas di dalam `files/` dan `explorer/`, dan bentuk refactor `connection/ssh.rs`
  supaya koneksi terautentikasi bisa dipakai tanpa terminal, asalkan perilaku tab Nexus
  tidak berubah (tes yang ada tetap lulus).
- Cara menggambar daftar panjang (daftar seragam gpui atau setara).
- Nilai piksel yang tidak tertulis di sini dibaca dari berkas Dart yang disebut.
- Ikon Material yang belum ada di `assets/icons` diambil dari
  `google/material-design-icons` (satu-satunya pemakaian jaringan yang diizinkan).

## 7. Verifikasi

- **Core, otomatis:** model dan format; urut (fixture Dart); semua tes pane Dart; daftar
  lokal di folder sementara (termasuk folder hilang dan akar tanpa `..`); remah dan validasi
  path; pengurai `ls -la`; daftar remote terhadap server SSH uji dalam proses dengan SFTP;
  server tanpa SFTP (jalur `ls`); server yang menjawab seperti tmsh (uji shell, pembungkus
  `run util bash`, akses ditolak); `ls` berstatus bukan 0 → galat; cache koneksi (pakai
  ulang, buat ulang setelah putus, dua permintaan bersamaan satu koneksi); hasil usang
  dibuang.
- **Tampilan, otomatis:** tes gpui untuk tata letak (ukuran di bagian 5), tab, pintasan,
  mouse, filter, urut, menu, tiga dialog, keadaan memuat/galat/kosong.
- **Di layar:** tangkapan jendela biner rilis di folder sementara untuk pane lokal (tiga
  kepadatan, dua tema ikon, pane tunggal dan ganda), dicatat di ledger visual.
- **Oleh pemilik:** server sungguhan, terutama F5: konek, jelajah, pesan saat akses bash
  ditolak.

## 8. Keputusan

Dipaparkan ke pemilik 2026-12-13; hanya nomor 4 yang dikoreksi (F5 harus didukung), sisanya
tidak dibantah:

1. Yang belum berfungsi tidak ditampilkan: tombol, pintasan, butir menu, dan baris bantuan
   untuk salin, pindah, hapus, edit, kompres, terminal CLI, "buka di pane sebelah". Enter
   pada berkas belum berbuat apa-apa.
2. Ditiru dari Dart apa adanya: pane remote mulai di `/home`; berkas tersembunyi selalu
   tampil; tidak ada daftar drive; kursor ke baris pertama saat naik folder.
3. Diperbaiki: hasil daftar yang usang dibuang (tiap muat diberi nomor urut per pane; hanya
   hasil nomor terakhir yang dipakai); folder lokal yang tidak ada tampil sebagai galat.
4. Jalur shell `ls -la` dibangun, termasuk F5 tmsh (syarat pemilik), dengan stdout/stderr
   dipisah dan status keluar diperiksa.
5. Host cadangan ikut dipakai (Dart mengabaikannya di File Explorer).
6. Tipe node lama (NM Jump, OAM, FE) dan lompatan FE tidak dibuat.

Keputusan saya, belum dibahas:

7. Satu daftar folder dibatasi 30 detik; lewat itu menjadi galat (Dart bisa menggantung).
8. Uji shell tmsh dijalankan sebelum SFTP, bukan setelah SFTP gagal.
9. Dua permintaan koneksi bersamaan ke sasaran yang sama berbagi satu koneksi.
10. Kunci cache koneksi tidak memuat kata sandi (seperti Dart); kredensial yang diubah
    lewat dialog melupakan koneksi lama lebih dulu supaya yang baru benar-benar dipakai.
11. Bilah aksen pembatas pane muncul tanpa jeda dan tanpa pudar (aturan tanpa animasi).
12. Menu klik kanan baris berkas hanya `Mark`/`Unmark` dan `Refresh` sampai bagian 4.
13. `Tab` tetap memindah pane aktif saat pane tunggal (keanehan Dart, ditiru).

## 9. Jawaban atas pemeriksaan pembangun (2026-12-13)

Dari kode dan dari Dart:

- **`russh-sftp`:** versi `3.0.1`, sama dengan yang dipakai `native/sftp_engine` Dart
  bersama `russh 0.65`. Crate ini tidak bergantung pada `russh` (bekerja di atas aliran
  baca-tulis apa pun), jadi tidak ada risiko dua salinan `russh`. Sudah ada di cache cargo
  mesin ini. Tugas pertama rencana: menambah dependensi dan membuktikan daftar folder jalan.
- **Edit Credentials pada sesi berkunci:** seperti `copyWith` Dart, kunci dan jump tetap;
  hanya username dan kata sandi (cadangan setelah kunci) yang diganti.
- **Tinggi strip tab Explorer 38** dan "+" 34x38 memang nilai Dart untuk halaman ini
  (`main_screen.dart:1442`); strip Nexus 36. Gaya dan lebar tab sama, tinggi strip berbeda.
- **`nexus/tab_strip.rs`** hanya berisi hitungan dan tampilan; penggambaran tab ada di
  `nexus/view.rs` dan harus diekstrak menjadi komponen bersama. **`palette/view.rs`**
  terikat pada isi palet perintah; pemilih node butuh ekstraksi rangka daftar-modal
  generik. Keduanya tugas tersendiri di rencana, dengan syarat tampilan Nexus dan palet
  tidak berubah (tes yang ada tetap lulus).
- **`SshSpec::from_route(&ResolvedRoute, home)`:** `home` dari `Workspace`.

Keputusan saya:

14. **Server uji:** `crates/nexus-core/tests/support` diperluas dengan `exec_request`
    (stdout, stderr dan status keluar terpisah; jawaban ala tmsh) dan `subsystem_request`
    untuk SFTP memakai sisi server `russh-sftp` di atas folder sementara. Ini bagian dari
    pekerjaan, bukan tambahan.
15. **Host key untuk koneksi explorer:** permintaan memakai `session: None` (tidak ada tab
    terminal). Dua pane yang menunggu sasaran yang sama berbagi satu koneksi, jadi satu
    dialog. Dialog yang masih terbuka dibatalkan bila tidak ada lagi pane yang menunggu
    koneksi itu (tab atau pane ditutup, atau node diganti).
16. **Batas waktu konek** sama dengan tab Nexus (TCP 10 detik, banner 10 detik), bukan 15
    detik milik mesin Dart; menggantikan angka di 4.4. SFTP init 10 detik dan daftar 30
    detik tetap.
17. **Pintasan `Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`** ditangani halaman Explorer sendiri saat
    halaman itu tampil, bukan lewat perute global Nexus.
