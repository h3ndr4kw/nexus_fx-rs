# File Explorer, bagian 3: transfer (copy, move, upload, download, clipboard)

Acuan: aplikasi Dart `nexus_fx` commit `eec7d17`: `transfer_manager.dart`,
`transfer_control.dart`, `file_explorer_service.dart` (439-545, 750-1225),
`transfer_status_bar.dart`, `transfer_taskbar_progress.dart`, `system_clipboard.dart`,
`file_explorer_view.dart` (786-1075, 1090-1157), `file_explorer_message_dialogs.dart`.
Lanjutan dari bagian 1 (jelajah) dan bagian 2 (operasi berkas).

## 1. Tujuan

Berkas dan folder bisa disalin dan dipindah antara dua pane, apa pun isinya: komputer ini,
node SFTP, node shell saja, dan F5 (tmsh). Pemilik secara khusus meminta berkas di F5 bisa
diunduh. Transfer berjalan di latar; halaman dan tab lain tetap bisa dipakai.

Bukan tujuan: editor, compare, arsip, merge, pane CLI (bagian 4). Notifikasi toast Windows
(`transfer_notifier.dart`) ditunda ke tahap pencocokan akhir; ini keputusan saya, lihat 8.

Anti-tujuan: transfer yang dilaporkan berhasil padahal berkasnya tidak utuh; sumber yang
terhapus oleh Move sebelum tujuannya pasti utuh; kontrol yang tampil tetapi tidak bekerja.

## 2. Pendekatan

1. **Antrean transfer di `nexus-core`, satu mesin (dipilih).** Struktur `TransferManager`
   Dart dipindahkan ke core: job, antrean, jalur per node, batal, jeda, konflik, ulang.
   I/O memakai koneksi yang sudah ada (`RemoteLink`). Bisa diuji tanpa jendela dengan
   server tiruan yang sudah ada.
2. Dialog progress modal per tab. Lebih sederhana, tetapi memblokir tab dan Dart sudah
   meninggalkannya. Ditolak.
3. Menjalankan `scp`/`sftp.exe`. Tidak bisa tmsh, aturan host key jadi dua. Ditolak.

Dart punya dua mesin (klien Dart di thread UI dan `sftp_engine.dll`) dan lencana
`SLOW MODE` bila mesin lambat terpakai. Di sini hanya ada satu mesin, di luar thread UI,
jadi `SLOW MODE` tidak ada dan tidak ditampilkan.

## 3. Yang dilihat pengguna

### 3.1 Tombol dan menu

| Tombol | Menu baris | Arti |
|---|---|---|
| `c` | `Copy to Other Pane` (+ ` (N items)`); dengan satu pane `Copy to <nama node pane lain>` | salin ke folder pane lain (juga bila tersembunyi) |
| `m` | `Move to Other Pane` (+ ` (N items)`); satu pane: `Move to <nama node>` | pindah ke folder pane lain |
| `Ctrl+C` | `Copy to Clipboard` (+ ` (N items)`) | berkas ke clipboard Windows |
| `Ctrl+V` | `Paste from Clipboard` (juga di menu kosong) | tempel berkas atau gambar |

Teks, urutan dan letak butir menu mengikuti `file_explorer_view.dart` 2330-2470. Sasaran
sama dengan bagian 2 (baris bertanda, atau baris kursor). Dengan satu pane (`Ctrl+D`),
`c` dan `m` berkata seperti Dart (dibaca saat membangun). Baris bantuan `c`, `Ctrl+c`,
`m`, `Ctrl+v` ditambahkan di tempat Dart menaruhnya.

Dialog konfirmasi (kerangka bagian 2, `y`/`n`):

- `COPY CONFIRMATION`: `Are you sure you want to copy 'X'?` / `... copy N items?`,
  baris kedua `To: <path> (<label node>)`, tombol `Copy`. Tidak merah; fokus di `Copy`.
- `MOVE CONFIRMATION`: sama dengan kata `move`, tombol `Move`.
- Tanpa sasaran: `No item selected to copy.` / `No item selected to move.`

Setelah disetujui: status `<judul job> → <tujuan> (in background, see transfer bar)`.
Saat job milik tab ini selesai: status berisi ringkasan hasil, tanda baris yang sudah
terkirim dilepas, dan setiap pane (di tab mana pun) yang menampilkan folder sumber atau
tujuan dibaca ulang.

### 3.2 Seret dan lepas

Baris (bukan `..`) bisa diseret; yang bertanda ikut semua. Dilepas di pane lain atau di
baris folder. Aturan `_canDropIntoDirectory` dipakai apa adanya (tidak ke folder asal,
tidak ke dirinya atau anaknya).

- Pane yang sama, ke subfolder: `MOVE TO FOLDER`, `Are you sure you want to move 'X' into
  'F'?` / `... move N items into 'F'?`, `Destination: <path>`, tombol `Move`.
- Pane lain: `DRAG & DROP TRANSFER`, `Transfer 'X' to <label> (<folder>)?` /
  `Transfer N items to ...`, `Target: <path>`, tombol `Copy`, `Move`, `Cancel`.

Seret dari Windows Explorer ke aplikasi tidak ada di Dart dan tidak dibuat.

### 3.3 Clipboard

- `Ctrl+C` di pane lokal: path berkas ditaruh sebagai daftar berkas (CF_HDROP), bisa
  ditempel di Windows Explorer. Status `Copied N item(s) to clipboard`.
- `Ctrl+C` di pane node: diunduh dulu ke folder sementara, lalu ditaruh di clipboard.
  Status `Downloading N item(s) for clipboard (see transfer bar)...`, lalu hasilnya.
- `Ctrl+V`: daftar berkas di clipboard disalin ke folder pane aktif (satu job per folder
  asal). Tanpa berkas tetapi ada gambar: disimpan sebagai `image_YYYYMMDD_HHMMSS.<ext>`
  lalu disalin. Selain itu: `Clipboard has no files or image to paste.`
- Folder sementara clipboard ada di bawah folder temp sistem dan dibersihkan saat aplikasi
  dibuka dan ditutup, seperti `ClipboardTempStore`.

gpui sudah membaca berkas dan gambar dari clipboard; menulis daftar berkas ditambahkan di
`vendor/gpui-pre-windows/src/clipboard.rs` (sekarang dilewati).

### 3.4 Bilah transfer

Di bawah isi jendela, di semua halaman, hanya saat ada job. Tata letak, ukuran, warna,
ikon dan teks dari `transfer_status_bar.dart`:

- Baris ringkas: satu job aktif → `<judul> → <tujuan> · <rinci>`; beberapa →
  `N transfers · P paused · Q queued · 37%`; hanya yang selesai → ringkasan terakhir
  `(+N more)`. Batang progress 140 px, tombol buka/tutup daftar.
- Daftar (`TRANSFERS (N)`): per job judul, rinci, batang 120 px, tombol jeda/lanjut,
  batal, ulang (`Retry the N unfinished item(s)`), tutup; `Clear finished`, `Pause all`,
  `Resume all`, `Cancel all`.
- Baris konflik (bingkai kuning): `File 'X' already exists in <tujuan>` /
  `Folder 'X' already exists in <tujuan> (Replace deletes the existing folder first)`,
  kotak `Apply to all (N more)` bila masih ada sisa, tombol `Replace`, `Keep both`,
  `Skip`, dan batal.
- Rinci job: `Cancelling…`, `Paused · 40%`, `Pausing after the current file (X)…`,
  `Waiting for your decision: 'X' already exists`, `Queued (waiting for a free slot or
  same host)`, atau `i/n · berkas · ukuran · ~sisa waktu`.
- Job selesai hilang sendiri setelah 5 detik, kecuali yang gagal atau batal (perilaku
  persisnya dibaca dari `_scheduleLinger`).

Ringkasan hasil: `Copied N item(s), skipped K to <tujuan>`, `Copy cancelled (a/n items
transferred)`, `Copy failed: <sebab>`; `Moved`/`Move` untuk pindah.

### 3.5 Taskbar dan menutup aplikasi

Ikon taskbar menampilkan rata-rata progress job aktif dalam langkah 1% (ITaskbarList3),
dan bersih saat tidak ada. Menutup aplikasi saat ada job aktif bertanya dulu, dengan teks
Dart (`main_screen.dart` 600-650).

## 4. Mesin transfer (`crates/nexus-core/src/files/transfer/`)

### 4.1 Job dan antrean

`TransferJob`: id, copy/move, daftar butir, node dan folder sumber, node dan folder
tujuan, pemilik (id tab), status `Queued | Running | Completed | Cancelled | Failed`,
progress 0..1, butir selesai, berkas kini, byte kini/total, konflik yang menunggu,
kebijakan konflik, path yang terkirim dan yang dilewati, galat, waktu mulai/selesai dan
lama jeda (untuk perkiraan sisa waktu, rumus Dart).

Antrean seperti Dart: paling banyak 3 job berjalan; job yang menyentuh node yang sama
berjalan satu per satu sesuai urutan masuk (job yang batal saat antre tidak membuat job
di belakangnya menyalip); job lokal saja tidak memakai jalur node.

`Workspace` memberi: `enqueue_transfer(...) -> id`, `transfers() -> Vec<snapshot>`,
`cancel/pause/resume/retry/dismiss(id)`, `pause_all/resume_all/cancel_all/clear_finished`,
`resolve_conflict(id, pilihan, untuk_semua)`, dan langganan perubahan (paling sering 10
kali per detik per job, perubahan status selalu) serta peristiwa "job selesai".

### 4.2 Per butir

Urutan Dart: periksa batal dan jeda; butir yang tujuannya adalah dirinya sendiri dilewati;
isi folder tujuan dibaca sekali (nama dibandingkan tanpa beda huruf besar di Windows
lokal); bila nama sudah ada, tanya (atau pakai kebijakan): `Skip`, `Keep both`
(`nama (1).ext`, folder tanpa pemisahan ekstensi, bebas juga dari nama butir berikutnya),
`Replace`. Bila daftar tujuan gagal dibaca, job gagal dengan sebabnya (Dart: lanjut tanpa
pemeriksaan dan menimpa).

Jalur menurut sumber dan tujuan:

| Sumber → tujuan | Cara |
|---|---|
| lokal → lokal | salin per berkas dengan progress; pindah: `rename`, bila beda drive salin lalu hapus |
| node → node yang sama | pindah: rename SFTP, bila gagal `mv`; salin: `cp -R` di node, progress dari ukuran tujuan tiap 800 ms, 1% terakhir ditahan |
| lokal → node | SFTP; tanpa SFTP `cat > berkas` dengan isi lewat stdin (tmsh: lewat `run util bash`) |
| node → lokal | SFTP; tanpa SFTP `cat berkas` ke disk (tmsh: lewat `run util bash`) |
| node → node lain | dialirkan langsung dari node sumber ke node tujuan lewat pipa di memori (tanpa folder sementara); progress mengikuti sisi unduh |

Folder ditelusuri per isi; progress satu butir adalah byte terkirim dibanding ukuran
seluruh pohonnya (diukur dulu).

### 4.3 Keutuhan (lebih ketat daripada Dart)

- Setiap berkas ditulis dulu dengan nama sementara `<nama>.<pid>-<n>.nexus-part` (unik per
  berkas dan per job, jadi berkas asli bernama `a.nexus-part` atau job lain tidak tertimpa)
  di folder tujuan, lalu diganti namanya setelah ukurannya sama dengan sumber. Berkas
  setengah jadi tidak pernah memakai nama akhir, dan dihapus bila gagal atau batal. Bila
  nama tujuan ternyata terisi saat akan diberi nama (job lain), butir itu gagal, bukan
  menimpa. Sisa `.nexus-part` dari aplikasi yang ditutup paksa tidak dibersihkan.
- `Replace` pada berkas: berkas lama baru diganti setelah yang baru utuh. `Replace` pada
  folder: folder lama dihapus dulu, seperti Dart dan seperti kata baris konflik.
- Unduhan lewat `cat`: ukuran diminta dulu lewat shell; jumlah byte harus sama dan
  perintah harus selesai tanpa galat. Teks galat shell tidak pernah menjadi isi berkas.
- Unggahan lewat `cat`: ukuran di node diperiksa setelahnya.
- Pindah lintas node atau lintas drive: sumber dihapus hanya setelah seluruh butir itu
  terkirim dan terperiksa. Gagal di tengah: sumber utuh.
- Diam 30 detik tanpa data (`transferIdleTimeout` Dart)
  menggagalkan butir dengan pesan Dart (`Download stalled: ...`, `Upload stalled: ...`).
- Semua path dalam perintah shell dikutip tunggal dengan `--` (Dart memakai kutip ganda,
  yang menjalankan `$(...)` dalam nama berkas). Status perintah dibaca dari penanda
  bagian 2.
- Nama dari node yang tidak sah di Windows (`a:b`, berakhir titik atau spasi, memuat
  `\`, nama perangkat seperti `CON`): berkas itu dilewati dan transfer lanjut; tidak
  ditulis dengan nama lain. Ringkasan hasil menyebut jumlahnya (`, N not valid on
  Windows`). Pada Move, sumber butir yang isinya ada yang dilewati tidak dihapus.
- Di dalam folder yang ditransfer: link ke folder tidak dimasuki dan dicatat sebagai
  dilewati; link ke berkas disalin sebagai isinya.
- Unggah lewat tmsh tanpa batas 50 MB Dart bila tmsh meneruskan isi lewat stdin (diperiksa
  sekali per koneksi); bila tidak, dikirim sebagai potongan base64 seperti Dart, dengan
  batas 50 MB dan pesan Dart. Bila `run util bash` ditolak: pesan bagian 1.
- Tidak pernah ke dirinya sendiri: Copy/Move folder ke dalam folder itu sendiri atau
  subfoldernya menggagalkan job dengan pesan (sumber utuh); `Replace` atas folder yang
  memuat butir yang dibawa juga ditolak. Satu host (host, port, user sama) lewat dua sesi
  dianggap tempat yang sama untuk pemeriksaan ini.
- Di Windows, dua nama yang hanya beda huruf besar/kecil di satu folder sumber (`Makefile`,
  `makefile`): yang kedua dilewati dan dihitung seperti nama tak sah, jadi Move menyimpan
  sumbernya.
- Jawaban konflik hanya berlaku untuk nama yang ditanyakan (klik ganda tidak menjawab
  konflik berikutnya yang belum terlihat).
- Pindah di tempat yang sama dengan `Replace` pada berkas: berkas lama tidak dihapus lebih
  dulu, melainkan diganti saat yang baru siap (`rename`/`mv -f`).

### 4.4 Batal dan jeda

- Batal: job antre langsung `Cancelled`; job berjalan berhenti di potongan berikutnya dan
  kanal yang macet ditutup. `cp`/`mv` di node tidak bisa dihentikan dengan aman: pesannya
  `Cancelled (the copy may still finish on the node).`
- Jeda: aliran byte berhenti di antara potongan; `cp`/`mv` di node berhenti di butir
  berikutnya (`Pausing after the current file (X)…`). Waktu jeda tidak dihitung.
- Ulang: job gagal atau batal diganti job baru berisi butir yang belum terkirim dan belum
  dilewati.
- Koneksi putus: job gagal dengan sebabnya; `Retry` menyambung lagi.

## 5. Tampilan (`crates/nexus-app/src/`)

- `explorer/transfer.rs`: tombol, menu, dialog konfirmasi, seret-lepas, clipboard, dan
  apa yang terjadi saat job selesai. Pane yang sedang menjalankan operasi bagian 2 tetap
  boleh menjadi sumber atau tujuan transfer.
- `widgets/transfer_bar.rs` + `shell/root.rs`: bilah transfer di semua halaman.
- `platform/taskbar.rs`: progress taskbar.
- Dialog tiga tombol (`Copy`/`Move`/`Cancel`) sebagai varian dialog konfirmasi bersama.

## 6. Pengujian

- Core: antrean (batas 3, jalur per node, batal saat antre), konflik (tiga pilihan,
  untuk semua, nama `Keep both`), setiap jalur di tabel 4.2 pada SFTP, shell dan tmsh
  dengan server tiruan (diperluas: baca/tulis berkas SFTP, `cat`, `cp`, `stat`), keutuhan
  4.3 (putus di tengah, ukuran tidak sama, teks galat shell, pindah yang gagal tidak
  menghapus sumber, nama tidak sah, nama berbahaya dikutip), batal, jeda, ulang.
- App: tombol dan menu membuka dialog yang benar, job masuk antrean, bilah menampilkan
  teks yang benar untuk tiap keadaan, konflik dijawab dari bilah, pane dibaca ulang.
- Akhir: tes seluruh workspace, clippy, review seluruh branch oleh reviewer independen,
  build release, `--smoke`, tangkapan layar bilah dan dialog.
- Hanya pemilik yang bisa: unggah dan unduh di Linux dan F5 asli, berkas besar, salin ke
  dan dari Windows Explorer lewat clipboard.

## 7. Urutan kerja

1. Core: I/O berkas per jalur (lokal, SFTP, shell, tmsh) dengan progress, batal, jeda.
2. Core: job, antrean, konflik, ulang, permukaan `Workspace`.
3. App: `c`/`m`, menu, dialog, bilah transfer, baca ulang pane. **Berhenti di sini:**
   build release diberikan ke pemilik untuk mencoba unduh dan unggah di F5 asli.
4. App: clipboard (termasuk tambalan vendor) dan seret-lepas.
5. App: taskbar, tanya saat menutup, bantuan, README, ledger visual.
6. Review, perbaikan, release, smoke, tangkapan layar.

## 8. Keputusan saya yang perlu dilihat pemilik

1. Notifikasi toast Windows saat transfer selesai di latar ditunda ke pencocokan akhir.
2. Berkas ditulis dengan nama sementara `.nexus-part` lalu diganti nama (4.3).
3. Daftar tujuan yang gagal dibaca menggagalkan job; Dart lanjut dan menimpa.
4. Nama node yang tidak sah di Windows dilewati dan dilaporkan; Move tidak menghapus
   sumbernya (disetujui pemilik 2026-12-15).
5. Tidak ada `SLOW MODE`. Batas 50 MB di tmsh hanya berlaku bila tmsh tidak meneruskan stdin.
