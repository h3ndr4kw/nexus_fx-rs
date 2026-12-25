# File Explorer, bagian 2: operasi berkas di tempat

Tanggal: 2026-12-13. Acuan: aplikasi Dart `nexus_fx` commit `eec7d17`.
Singkatan: V = `lib/widgets/file_explorer_view.dart`, S = `lib/services/file_explorer_service.dart`,
L = `lib/services/local_file_operations.dart`, M = `lib/widgets/file_explorer_message_dialogs.dart`.
Dasar: bagian 1 (`2026-12-13-nexus-fx-rs-file-explorer-jelajah-design.md`), branch
`parity-file-explorer-ops` di atas `parity-file-explorer-browse`.

## 1. Tujuan

Pane File Explorer bisa mengubah isi folder yang sedang dibuka, di komputer ini dan di node
remote (SFTP, shell, F5/tmsh): **hapus, ganti nama, berkas baru, folder baru, salin path**.

**Bukan bagian ini** (temuan dari kode Dart): salin dan pindah ke pane sebelah, tempel dari
clipboard, dan salin berkas ke clipboard semuanya berjalan lewat antrean transfer Dart
(`TransferManager`, V:881-1124), termasuk penanganan nama bentrok. Itu satu kesatuan dengan
unggah/unduh, jadi dikerjakan di bagian 3. Tombol, menu, dan pintasannya (`C`, `M`, `Ctrl+C`,
`Ctrl+V`) tetap tidak ditampilkan sampai saat itu.

Anti-tujuan: operasi yang melaporkan berhasil padahal gagal; perintah shell yang bisa
disusupi lewat nama berkas; menghapus isi yang ditunjuk sebuah link.

## 2. Pendekatan

Dipilih: operasi di `nexus-core` (`files/ops.rs`, tanpa UI, diuji terhadap folder sementara
dan server uji bagian 1), dipanggil lewat `Workspace`, dan tampilannya di
`nexus-app/src/explorer/`. Sama dengan pola bagian 1.

Tidak dipilih:
- Memakai `files/service.rs` lama: API-nya memakai model lama, tanpa remote, dan menimpa diam-diam.
- Menjalankan operasi lewat antrean transfer: Dart sendiri menjalankannya langsung, dan antreannya belum ada.

## 3. Core (`crates/nexus-core/src/files/ops.rs`)

Semua mengembalikan `Result<_, FilesError>`; pesan galat tidak pernah memuat kata sandi.

```rust
/// Nama baru yang diketik: di-trim. Galat (teks persis):
/// kosong -> "This field cannot be empty."
/// berisi '/' atau '\\' -> "A name cannot contain / or \\."
/// "." atau ".." -> "'.' and '..' are not names."
pub fn validate_new_name(name: &str) -> Result<String, &'static str>;

impl Workspace {
    pub async fn create_file(&self, target: &NodeTarget, dir: &str, name: &str) -> Result<(), FilesError>;
    pub async fn create_dir(&self, target: &NodeTarget, dir: &str, name: &str) -> Result<(), FilesError>;
    pub async fn rename_entry(&self, target: &NodeTarget, path: &str, new_name: &str) -> Result<(), FilesError>;
    pub async fn delete_entry(&self, target: &NodeTarget, path: &str, is_dir: bool) -> Result<(), FilesError>;
}
```

Aturan bersama:
- **Nama yang sudah ada ditolak** sebelum apa pun diubah: `'{name}' already exists.` Berlaku
  untuk berkas baru, folder baru, dan ganti nama (ganti nama ke nama yang sama: tidak berbuat
  apa-apa, berhasil). Lokal di Windows membandingkan tanpa beda huruf besar/kecil, kecuali ganti
  nama yang hanya mengubah huruf besar/kecil, yang diizinkan.
- Path anak: lokal `dir` + pemisah + `name`; remote `remote_child(dir, name)` dari bagian 1.

Lokal (di `spawn_blocking`):
- Berkas baru: `OpenOptions::new().write(true).create_new(true)`. Folder baru: `create_dir`.
- Ganti nama: `std::fs::rename` ke saudara di folder yang sama.
- Hapus: dari `symlink_metadata`. Link atau junction ke folder: link-nya saja yang dihapus
  (`remove_dir`, lalu `remove_file` kalau gagal), isinya tidak disentuh. Folder: `remove_dir_all`.
  Lainnya: `remove_file`. Yang sudah tidak ada: galat `'{name}' no longer exists.`

Remote, lewat `RemoteLink` bagian 1 (satu koneksi per node, dipakai bersama pane):
- **Dengan SFTP:** cek ada lewat `lstat`; berkas baru `open(CREATE|EXCL|WRITE)` lalu tutup; folder
  baru `mkdir`; ganti nama `rename`; hapus berkas atau link `remove`.
- **Hapus folder, atau node tanpa SFTP (termasuk setiap F5):** lewat shell dengan
  `shell_quote` bagian 1 (tanda kutip tunggal) dan `--` sebelum path:
  `rm -rf -- 'p'`, `mv -- 'a' 'b'`, `mkdir -- 'p'`, `: > 'p'` setelah cek `test -e`.
  Cek ada: `test -e 'p' || test -L 'p'`.
- **Status keluar diperiksa.** Bukan 0: galat berisi baris pertama stderr (atau stdout), tanpa
  awalan nama perintah bila ada, mis. `cannot remove '/x': Permission denied`. Tanpa status
  keluar dan tanpa stderr dianggap berhasil (sebagian server tidak mengirimnya).
- Node ber-SFTP tanpa shell (perintah ditolak): hapus folder berjalan lewat SFTP, menurun ke
  dalam (`readdir`, `remove`, `rmdir`), link tidak diikuti.
- Batas waktu: 30 detik untuk buat dan ganti nama, 10 menit untuk hapus; lewat itu galat
  `The node did not answer within {n} s`.
- Koneksi yang ternyata sudah mati: sekali lagi di koneksi baru, seperti daftar folder.

Uji: folder sementara untuk lokal (termasuk junction dan nama yang sudah ada); server uji
bagian 1 diperluas dengan `rm`, `mv`, `mkdir`, `test`, `:` dan operasi SFTP tulis, termasuk
jalur tmsh dan balasan "Permission denied".

## 4. Tampilan

### 4.1 Sasaran (`_getTargetItems`, V:739)
Kalau ada baris bertanda: semua baris bertanda yang sedang terlihat (lolos filter), tanpa `..`.
Kalau tidak: baris kursor, kecuali `..`. Kalau tidak ada: kosong. Selalu pane aktif.

### 4.2 Pintasan (V:1932-2190), tanpa Ctrl dan Alt, hanya saat tombol turun pertama
| Tombol | Aksi |
|---|---|
| `Delete`, `d` | Hapus |
| `r` | Ganti nama |
| `n` | Berkas baru |
| `Shift+n` | Folder baru |

Tidak berlaku saat kolom filter berfokus, saat dialog terbuka, atau saat sidebar berfokus
(aturan bagian 1). Dialog bantuan dan tabelnya ditambah empat baris ini dengan kata-kata Dart.

### 4.3 Menu klik kanan
*Sejak 2026-12-25 menu baris diawali tombol Cut, Copy, Rename, Delete dan diakhiri dua item Windows:
lihat `2026-12-25-nexus-fx-rs-menu-baris-ikon-design.md`. Urutan di bawah ini adalah yang lama.*

Baris (bukan `..`), urutan Dart (V:2436-2469) untuk yang sudah ada:
`Open` (folder) · `Copy Path{suffix}` · `Rename` (`R`, mati bila sasaran bukan 1) ·
`Mark`/`Unmark` (`Space`) · `Delete{suffix}` (`Del`, teks merah) · pemisah · `New File` (`N`) ·
`New Folder` (`Shift+N`) · `Refresh`.
Area kosong (V:2342-2356): `New File` · `New Folder` · `Copy Path` · pemisah · `Refresh` ·
`Select All` · `Filter` · pemisah · `Go to Path...` · `Parent Folder` · `Switch Node...` ·
`Dual Pane`/`Single Pane`.
`{suffix}` = ` ({n} items)` bila sasaran lebih dari satu. Klik kanan pada baris yang tidak
bertanda memindahkan kursor ke baris itu dulu (perilaku bagian 1).

### 4.4 Hapus (V:1158)
- Tanpa sasaran: status `No item selected to delete.`
- Dialog konfirmasi (`FileExplorerConfirmDialog`, lebar 480, aksen merah, ikon bahaya):
  judul `DELETE CONFIRMATION` (tampil `Delete Confirmation`), pesan 1
  `Are you sure you want to delete '{name}'?` atau `... delete {n} items?`, pesan 2
  `This operation is permanent and cannot be undone.`, tombol `Delete` dan `Cancel`.
  **Fokus awal di `Cancel`.** Tombol: `y` setuju, `n`/`Esc` batal, kiri/kanan pindah fokus,
  Enter/Spasi menekan tombol berfokus.
- Jalan: status `Deleting {n} item(s)...`, satu per satu berurutan.
- Berhasil: tanda dikosongkan, status `Successfully deleted {n} item(s).` (hijau), pane dimuat ulang.
- Gagal: berhenti di kegagalan pertama; status `Delete failed: {galat}` (merah, 8 detik), dan
  bila sudah ada yang terhapus ditambah ` ({k} of {n} deleted)`. **Pane tetap dimuat ulang** dan
  tanda yang sudah terhapus dilepas (Dart tidak memuat ulang dan baris terhapus tetap tampil).
- Pane lain yang menampilkan folder yang sama di node yang sama (di tab mana pun) ikut dimuat ulang.

### 4.5 Ganti nama (V:1256)
- Tanpa sasaran: `No item selected to rename.` Lebih dari satu sasaran: status
  `Select one item to rename.` (Dart diam-diam mengganti nama yang pertama).
- Dialog isian (`FileExplorerPromptDialog`, lebar 460): judul `RENAME`, label `Rename to:`,
  berisi nama sekarang (tidak terseleksi), tombol `Cancel` dan `OK`, Enter mengirim.
  Galat di dalam dialog: teks `validate_new_name`.
- Berhasil: status `Renamed to '{name}'.`, pane dimuat ulang dengan kursor di nama baru; tanda
  pada path lama dilepas. Gagal: `Rename failed: {galat}`.

### 4.6 Berkas baru / folder baru (V:1202, V:1229)
- Dialog isian: `NEW FILE` + `Enter file name:`, atau `NEW FOLDER` + `Enter folder name:`, kosong.
- Berhasil: `Created file '{name}'.` / `Created directory '{name}'.`, kursor di nama baru.
  Gagal: `Create file failed: {galat}` / `Create directory failed: {galat}`.

### 4.7 Salin path (V:2292)
Teks biasa ke clipboard, path dipisah `\n`, tanpa host. Menu baris: path sasaran; area
kosong: path pane. Status `Path copied to clipboard.` atau `{n} paths copied to clipboard.`

### 4.8 Selagi operasi berjalan
Pane itu menampilkan statusnya dan menolak operasi kedua: status
`Another operation is still running in this pane.` Navigasi tetap bisa. Operasi yang selesai
setelah tab ditutup dibuang hasilnya (operasinya sendiri tidak dibatalkan).

Dialog konfirmasi dan dialog isian dibuat sebagai komponen yang bisa dipakai lagi oleh bagian
3 dan 4 (`PathDialog` bagian 1 menjadi satu pemakai dialog isian).

## 5. Keputusan

Meniru Dart apa adanya: teks, tombol, fokus awal dialog hapus di `Cancel`, hapus berurutan dan
berhenti di kegagalan pertama, `rm -rf` untuk folder remote, tanpa tempat sampah.

Berbeda dari Dart, dengan alasan:
1. **Galat perintah remote dilaporkan.** Dart tidak memeriksa status keluar, sehingga hapus
   yang ditolak server tetap bilang "Successfully deleted".
2. **Path dikutip aman.** Dart menaruh path di antara tanda kutip ganda; folder bernama
   `$(reboot)` akan menjalankan perintah itu di server.
3. **Nama divalidasi dan nama yang sudah ada ditolak.** Dart menerima `a/b.txt`, `..`, dan
   menimpa diam-diam saat ganti nama di remote.
4. **Link ke folder dihapus sebagai link.** Dart di Windows menghapus isi folder tujuannya.
5. **Setelah hapus yang gagal, pane dimuat ulang** dan jumlah yang terhapus disebut.
6. **`r` dengan beberapa sasaran ditolak** dengan pesan.
7. **Satu operasi per pane pada satu waktu.**
8. **Salin/pindah/tempel/clipboard berkas pindah ke bagian 3** (lihat bagian 1 dokumen ini).

## 6. Diserahkan ke pembangun
Nama fungsi dalam, pembagian tes, cara server uji meniru `rm`/`mv`, tata letak persis dialog
(dari M dengan ukuran di atas), ikon menu.

## 7. Verifikasi
Tes core dan tes gpui; `cargo test --workspace` dan clippy bersih; build rilis dan `--smoke`;
tangkapan jendela untuk dialog hapus, dialog isian, dan kedua menu; ledger visual
`docs/superpowers/plans/2026-12-13-file-explorer-ops-visual-ledger.md`. Yang hanya bisa
dicoba pemilik: operasi di server SSH dan F5 sungguhan.
