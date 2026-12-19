# File Explorer, bagian 4: lanjutan (rancangan)

Acuan: aplikasi Dart `nexus_fx`, commit `eec7d17` (`file_explorer_view.dart`,
`external_tools.dart`, `archive_commands.dart`, `text_diff.dart`,
`file_explorer_compare_dialog.dart`, `file_explorer_file_dialogs.dart`,
`explorer_cli_controller.dart`, `explorer_cli_connection.dart`, `explorer_cli_pane.dart`).
Bagian 1 sampai 3 sudah ada di `master` (jelajah, operasi berkas, transfer).

## 1. Tujuan

Menyelesaikan semua yang masih ada di File Explorer Dart tetapi belum di versi Rust, supaya
tombol dan menu yang sekarang disembunyikan ("tidak ada kontrol palsu") bisa ditampilkan
dengan fungsi yang nyata.

## 2. Isi, dan usul pemecahan

Bagian ini terlalu besar untuk satu rancangan, satu rencana, dan satu review. Saya usul
memecahnya menjadi empat tahap, masing-masing dengan siklus lengkap sendiri (rancangan
rinci, bangun, review, uji), urut dari yang paling kecil:

| Tahap | Isi | Tombol Dart |
|---|---|---|
| 4A | Buka dan lihat/sunting berkas, Merge | `Enter` pada berkas, `o`/`v`, `Ctrl+J`, menu "Open", "View/Edit", "Merge" |
| 4B | Compare dua berkas | `=`, menu "Select for Compare", "Compare Selected" |
| 4C | Compress dan Extract | `z`, `x`, menu "Compress", "Extract", pilihan format di Settings (sudah tersimpan) |
| 4D | Terminal CLI di samping pane | tombol CLI di pane, "Open in Other Pane", `Ctrl+T`/`Ctrl+W`/`Ctrl+Tab` di terminal |

Rancangan rinci tiap tahap (teks persis, dialog, tombol, perbedaan) saya tulis sebelum tahap
itu dibangun, sebagai tambahan di dokumen ini, dan Anda setujui dulu. Di bawah hanya ruang
lingkup, temuan, dan keputusan yang menentukan arah.

## 3. Temuan dari kode Dart

### 4A: buka, lihat/sunting, merge

- `Enter` atau `o`/`v` pada berkas: ekstensi dokumen, gambar, media, arsip, `exe`, `msi`,
  `html` dibuka dengan aplikasi bawaan Windows (`explorer.exe <path>`). Berkas `.log`/`.txt`
  menanyakan editor (`Notepad++`, `Neovim`, `VS Code`, `Zed`, atau penampil bawaan). `.pcap`,
  `.pcapng`, `.cap` dibuka di Wireshark (hanya yang lokal). Lainnya masuk penampil bawaan.
- Berkas di node diunduh dulu ke folder temp (`smart_e_he_preview_*`), lalu dibuka.
- Penampil bawaan: dialog `FileExplorerViewFileDialog` dengan isi teks yang bisa disunting dan
  tombol `Save`; simpan menulis isi kembali (SFTP, atau `echo <base64> | base64 -d` lewat shell).
- Merge: nama keluaran `merged_<millis>.<ekstensi>`; berkas lokal digabung dengan baris baru
  di antaranya; di node `cat "a" "b" > "tujuan"` tanpa baris baru, tanpa kutip aman, dan menimpa
  berkas yang sudah ada tanpa bertanya.

### 4B: compare

- Batas 20 MB per berkas, perbandingan teks per baris (`text_diff.dart`, 397 baris), dialog
  tersendiri 647 baris. "Select for Compare" menandai satu berkas yang bertahan antar folder.

### 4C: arsip

- Format dari Settings (`tarGz`, `tar`, `tarBz2`, `tarXz`, `zip`; nilai `file_explorer_archive_format`
  sudah ada di `settings.yaml` Rust). Lokal: `tar`/`bsdtar` dijalankan sebagai proses. Node:
  perintah `tar`/`zip` lewat shell dengan penghitung progres dari `-v`, dan status keluar
  dibungkus. Dialog progres tersendiri (`_ArchiveJob`). Satu pekerjaan arsip sekali jalan.

### 4D: terminal CLI

- Satu `ExplorerCliController` per halaman, berisi tab terminal yang tetap hidup walau panelnya
  disembunyikan. Tombol CLI mengganti satu pane menjadi terminal di folder pane sebelahnya
  (shell lokal untuk pane lokal; SSH ke host yang sama untuk node, memakai profil sesi bila ada,
  lalu `cd -- '<folder>'`). Tab terminal didaftarkan ke `SshService` (`registerConnection`); apakah tab itu
  lalu juga tampil di halaman Nexus belum saya periksa, dan harus dipastikan dulu.

## 4. Yang sudah ada di Rust dan bisa dipakai ulang

- Terminal: `TerminalView` (gpui) dan sesi di `Workspace`, sama dengan halaman Nexus.
- Setelan `file_explorer_archive_format` sudah dibaca dan ditulis.
- Mesin transfer (bagian 3) untuk mengunduh berkas node ke temp, dengan nama `.nexus-part`,
  pemeriksaan ukuran, dan pembatalan.
- Dialog `Confirm`/`Prompt`, bilah status, dan menu klik kanan dari bagian 2.

Yang belum ada: pencarian editor di PC, peluncur proses, penampil/penyunting teks, mesin
diff, mesin arsip, dan panel terminal di dalam halaman File Explorer.

## 5. Keputusan saya yang perlu Anda lihat

1. **Dipecah jadi 4A sampai 4D**, dibangun berurutan, masing-masing di branch sendiri dan
   di-merge sendiri. Alasan: tiap tahap mandiri dan bisa diuji; 4D (terminal) jauh lebih
   berisiko dan tidak boleh menunda yang lain.
2. **Tidak ada shell perantara untuk membuka program.** Editor dan aplikasi bawaan dijalankan
   langsung dengan argumen terpisah (tanpa `cmd.exe /c`), supaya nama berkas berisi `&` atau
   `"` tidak menjalankan perintah lain. Dart memakai `Process.start` juga, jadi perilakunya sama.
3. **Berkas dari node yang dapat dijalankan (`exe`, `msi` yang ada di daftar Dart, ditambah
   `bat`, `cmd`, `ps1`, `scr`, `com`, `lnk`, `vbs`, `jar`) tidak dibuka otomatis.** Dart
   mengunduh `exe`/`msi` lalu membukanya (jadi menjalankannya) tanpa bertanya. Usul saya: untuk berkas dari node, tampilkan
   pertanyaan "Run this file downloaded from <node>?" dengan `Cancel` sebagai fokus. Yang
   lokal dibuka seperti Dart. Ini beda dari Dart; setujukah?
4. **Merge tidak menimpa tanpa bertanya, dan tidak gagal diam-diam.** Nama keluaran yang sudah
   ada ditolak dengan pesan (seperti aturan nama baru di bagian 2). Di node, berkas digabung
   dengan baris baru di antaranya (sama seperti lokal Dart), dengan path dikutip aman.
5. **Merge dan simpan dari penampil ditulis lewat berkas sementara lalu diganti nama**, seperti
   transfer, supaya sambungan putus di tengah tidak meninggalkan berkas setengah jadi di nama
   aslinya.
6. **Toast Windows tetap ditunda** ke pencocokan akhir.

## 6. Yang belum saya pastikan

- Isi dialog Compare, cara kerja `text_diff.dart` dan format arsip rinci: dibaca saat tahap
  4B dan 4C dirancang. Rancangan di atas tidak menjanjikan apa pun tentang itu.
- Apakah tab terminal File Explorer muncul juga di halaman Nexus (4D).
- Apakah Notepad++, Neovim, VS Code, dan Zed terpasang di PC pengujian. Pencarian editor
  hanya bisa saya uji dengan program palsu; yang asli perlu Anda coba.

## 7. Urutan kerja

1. Anda setujui pemecahan dan enam keputusan di atas.
2. 4A: rancangan rinci, rencana, bangun, review, merge. Lalu 4B, 4C, 4D dengan cara sama.
3. Pencocokan akhir berdampingan dengan aplikasi Dart, uji di server Linux dan F5 asli.

---

# Tahap 4A (rinci): buka, lihat/sunting, merge

Disetujui pemilik 2026-12-16: pemecahan 4A sampai 4D dan enam keputusan di bagian 5.

## 8. Yang dibangun

### 8.1 Membuka berkas

`Enter`, `Right`, `l` pada berkas (bagian 1 tidak melakukan apa-apa), `o` atau `v` pada baris
kursor (juga pada folder, seperti Dart: `o`/`v` memanggil alur yang sama), dan menu baris
**Open / View** (untuk folder tetap **Open**). Alur, urut seperti Dart:

1. **Ekstensi aplikasi bawaan** (daftar Dart, tanpa beda huruf besar/kecil): `doc docx dot dotx
   rtf odt xls xlsx xlsm xlsb xlt xltx ods ppt pptx pps ppsx odp pdf vsd vsdx one msg eml png
   jpg jpeg gif bmp webp svg ico tif tiff mp3 wav mp4 mkv avi mov wmv zip rar 7z tar gz tgz
   iso exe msi html htm`. Berkas node diunduh dulu (8.2). Status: `Opening '<nama>' with the
   default application...`; bila gagal `No default application could open '<nama>'.`. Berkas
   node yang dapat dijalankan: pertanyaan dulu (keputusan 3 bagian 5, 8.4).
2. **`.log` atau `.txt`**: dialog **OPEN WITH** (8.3). Pilihan selain penampil bawaan: unduh bila
   node (`Downloading '<nama>' for preview in <editor>...`), jalankan editor (`Opening '<nama>'
   in <editor>...`); editor tak ada: `<editor> is not installed or failed to launch.` dan dialog
   **EDITOR NOT FOUND** (`<editor> is not installed or executable not found on this system.` /
   `Unable to open '<nama>'. Please make sure <editor> is installed and available in your
   PATH.`). Unduhan gagal: `Failed to download '<nama>': <galat>` dan dialog **DOWNLOAD
   FAILED** (`Failed to download remote file '<nama>'.`).
3. **`.pcap`, `.pcapng`, `.cap`**: dari node, dialog **REMOTE PCAP FILE** (`Cannot open remote
   pcap '<nama>' directly in Wireshark GUI.` / `Please copy/transfer this file to the Local
   Filesystem first, then open it in Wireshark.`) dan status `Remote pcap '<nama>' must be
   copied to local filesystem to open in Wireshark.`. Lokal: Wireshark dicari (jalur Dart,
   lalu `where.exe wireshark`) dan dijalankan (`Opening '<nama>' in Wireshark GUI...`); tak ada:
   dialog **WIRESHARK NOT FOUND** (`Wireshark GUI is not installed on this system.`); gagal
   start: **LAUNCH FAILED**.
4. **Lainnya**: penampil/penyunting bawaan (8.5).

Berkas tanpa ekstensi, atau berakhir titik, tidak masuk daftar 1. `exe`/`msi` lokal dibuka
seperti Dart.

### 8.2 Berkas node dibuka sebagai salinan lokal

Diunduh ke `%TEMP%\nexusfx_open\<millis>\<nama>` dengan jalur transfer bagian 3 (nama
sementara, ukuran dicek, tidak pernah setengah jadi). Tidak lewat antrean dan tidak muncul di
bilah transfer, seperti Dart (hanya teks status); halaman tetap bisa dipakai selama unduhan.
Nama yang tidak sah di Windows (`a:b`, dll.) gagal dengan pesan, tidak diganti. Folder
`nexusfx_open` dibersihkan dari yang lebih tua dari 24 jam saat dipakai, seperti clipboard.
Perubahan yang dibuat di editor luar tidak dikirim kembali ke node (sama dengan Dart; tertulis
di README).

### 8.3 Dialog OPEN WITH

Lebar 520. Judul `OPEN WITH`, ikon `OpenInNew`, baris nama berkas, lalu lima pilihan bernomor:
`1. Notepad++` (ikon `EditNote`), `2. Neovim (nvim)` (`Terminal`), `3. VS Code` (`Code`),
`4. Zed` (`Bolt`), `5. Built-in Viewer` (`Visibility`); yang bawaan, **Notepad++**, bertanda
`DEFAULT`. Kaki: `↑/↓ or j/k to move  ·  1-5 to choose  ·  Enter to open`, tombol `Cancel`.
Tombol: `Up`/`k`, `Down`/`j` (berputar), `1` sampai `5`, `Enter`, `Esc`/`q` batal. Pilihan
yang tidak terpasang tetap bisa dipilih dan berakhir dengan pesan "not installed", seperti Dart.

### 8.4 Menjalankan program (`nexus-core::files::external`)

UI-free dan bisa diuji dengan peluncur palsu (seperti `customEditorLauncher` Dart).

- **Pencarian editor** (Windows): jalur tetap Dart (Program Files, Program Files (x86),
  `%LOCALAPPDATA%\Programs`, dll.), lalu `where.exe <nama>`; hasil disimpan sekali per halaman.
- **Peluncuran tanpa shell**: `Command::new(exe).arg(berkas)`, tanpa `cmd.exe /c` dan tanpa
  `runInShell`. `.cmd`/`.bat` (VS Code `code.cmd`) lewat pelindung bawaan Rust untuk argumen
  skrip batch. **Neovim** (program konsol): di `wt.exe` bila ada, bila tidak di jendela konsol
  baru (`CREATE_NEW_CONSOLE`); tidak ada `cmd /c start`. Beda dari Dart, yang memakai
  `cmd /c start` dengan shell (nama berisi `&` atau `^` bisa menjalankan perintah lain).
- **Aplikasi bawaan**: `ShellExecuteW` dengan kata kerja `open` (Dart: `explorer.exe <path>`);
  hasilnya dibaca, jadi `No default application could open` benar-benar bisa muncul.
- **Berkas dapat-dijalankan dari node** (`exe msi bat cmd ps1 scr com lnk vbs jar`): sebelum
  diunduh, dialog `Run this file downloaded from <node>?` (`'<nama>' came from <host>. Opening
  it runs it on this computer.`) dengan `Cancel` sebagai fokus dan `Run` merah. Berlaku juga
  untuk `Open With ...` dari menu.
- **Buka folder node di editor** (menu klik kanan, hanya VS Code dan Zed, hanya bila
  terpasang, hanya node yang bukan FE): argumen `--folder-uri
  vscode-remote://ssh-remote+<user@host>[/hex]<path>` atau `ssh://<user@host[:port]><path>`,
  dengan pemeriksaan host/user/path yang sama dengan Dart (host
  `^[A-Za-z0-9_][A-Za-z0-9._:-]*$`, user `^[A-Za-z0-9_][A-Za-z0-9._-]*[$]?$`, path mulai `/`);
  bila tak lolos: `<editor> cannot open this host or user name.`. Status `Opening '<nama>' on
  <host> in <editor>...` (ditambah ` The jump host must be set in ~/.ssh/config.` bila ada jump
  host). Menu: `Open With Code`, `Open With Zed`, di menu baris dan menu area kosong.

### 8.5 Penampil/penyunting bawaan

Dialog lebar 860 x tinggi 600, judul = nama berkas (apa adanya), ikon `DescriptionOutlined`.
Isi: tombol **Save** (kanan atas; selama menyimpan teksnya `Saving...`), pita galat `Save
failed: <galat>` merah di bawahnya, lalu area teks monospace 12 px, tinggi baris 1,4, bisa
disunting. Setelah simpan: `File saved successfully` dan status halaman `Saved changes to
'<nama>'.`. `Ctrl+S` menyimpan, `Esc` menutup. Penyunting: widget `Editor` dari gpui-component;
**dibuktikan dulu dengan uji kecil** bahwa ia menahan berkas besar dan akhiran baris CRLF tanpa
mengubahnya, sebelum dipakai (8.8).

Beda dari Dart (bug di Dart):

- Isi yang gagal dibaca di Dart menjadi teks `[Error reading file content: ...]` yang bisa
  disimpan dan **menimpa berkas**. Di sini galat baca menampilkan dialog galat dan tidak
  membuka penyunting.
- Berkas yang bukan teks UTF-8 yang sah (ada byte NUL, atau urutan UTF-8 rusak) tidak dibuka
  untuk disunting: `'<nama>' is not a UTF-8 text file, so it cannot be edited here.` (Dart
  membaca dengan penggantian karakter lalu menyimpan, yang merusak berkas biner).
- Batas **10 MiB**: lebih besar, `'<nama>' is <ukuran>, over the 10 MiB the built-in viewer
  takes. Open it with an editor.` Dart tanpa batas.
- **Simpan utuh atau tidak sama sekali**: ditulis dulu ke `<nama>.<pid>-<n>.nexus-part` di folder
  yang sama, ukuran dicek, lalu menggantikan isi berkas. Lokal: `rename` menimpa. Node:
  `cat <sementara> > <berkas>` lalu hapus sementara, bukan `mv`, supaya mode, pemilik, dan link
  berkas asli tetap. (Penulisan SFTP langsung seperti Dart bisa meninggalkan berkas terpotong
  bila sambungan putus.)
- Berkas diubah pihak lain sejak dibuka (ukuran atau waktu ubah berbeda saat simpan): tanya
  `'<nama>' changed since it was opened. Overwrite it?` dengan `Cancel` sebagai fokus.
- Menutup dengan perubahan yang belum disimpan: tanya `Discard changes to '<nama>'?`
  (`Discard` merah, `Keep editing` fokus). Dart menutup begitu saja.

### 8.6 Merge (`Ctrl+J`)

- Perlu minimal 2 butir bertanda: `Please select at least 2 files to merge.` Folder: `Merge works
  on files, not folders.` (Dart: `cat` pada folder gagal di node.)
- Dialog `MERGE FILES`, label `Enter new filename for merged output:`, isi awal
  `merged_<millis>.<ekstensi berkas pertama, atau txt>`. Aturan nama = aturan nama baru bagian 2
  (tak boleh `/`, `\`, `.`, `..`, kosong; **nama yang sudah ada ditolak**).
- Status `Merging N files into <nama>...`, lalu `Successfully merged N files into '<nama>'.` atau
  `Merge failed: <galat>`; tanda dibersihkan dan folder dibaca ulang dengan kursor di hasilnya.
- Urutan = urutan baris di daftar. Di antara dua berkas ditambahkan satu baris baru (Dart
  lokal begitu, Dart node tidak; disatukan).
- Lokal: dialirkan ke berkas sementara lalu diganti nama. Node: dijalankan di node, tanpa
  mengunduh: `{ cat -- '<a>'; echo; cat -- '<b>'; } > '<sementara>'` lalu `mv`, semua dikutip
  tunggal, status keluar dibaca dari penanda (bagian 2), ukuran akhir dicek terhadap jumlah
  ukuran sumber ditambah baris baru. Sumber hilang di tengah: gagal, tidak ada hasil.
- Tidak ada item menu untuk Merge di Dart; di sini juga hanya `Ctrl+J` dan baris bantuan.

### 8.7 Tampilan

- Baris bantuan: kiri `o/v` `Edit File` (di tempat Dart), `Ctrl+j` `Merge Selected`; tes
  `the_help_lists_only_what_works` tidak lagi melarang `o/v` dan `Ctrl+j`. `Enter` pada berkas
  tidak lagi diam.
- Menu baris: `Open / View` (Enter) untuk berkas; `Open With Code`/`Open With Zed` setelah baris
  Open bila terpasang dan (lokal, atau node: berkas, atau folder pada node non-FE).
- Menu area kosong: `Open With Code`/`Open With Zed` setelah `Copy Path` (folder saat ini).
- Ikon baru: `OpenInNew`, `EditNote`, `Terminal`, `Code`, `Bolt`, `Visibility`,
  `DescriptionOutlined`, `Save`, `WarningAmber` (Material, dari `google/material-design-icons`).

### 8.8 Urutan kerja 4A

1. Inti: `files::external` (pencarian, peluncur palsu, argumen folder-node), `files::open`
   (unduh ke temp, baca/simpan teks utuh), `files::merge`; tes lewat server palsu bagian 3.
2. Uji kecil `Editor` gpui-component: 10 MiB, CRLF, simpan, tanpa mengubah byte.
3. App: alur buka, dialog OPEN WITH, penampil, dialog galat/konfirmasi, Merge, menu, bantuan.
4. Review independen seluruh cabang, perbaikan, tes penuh, build release, smoke, tangkapan layar.
5. Laporan, lalu pilihan merge / PR / biarkan.

## 9. Keputusan baru di 4A yang perlu Anda lihat

1. Tidak ada shell perantara untuk Neovim (jendela konsol baru), beda dari Dart.
2. Penampil bawaan menolak berkas non-UTF-8 dan lebih dari 10 MiB; galat baca tidak pernah
   menjadi isi yang bisa disimpan; simpan utuh-atau-tidak, dengan pertanyaan bila berkas
   berubah dan bila ada perubahan belum disimpan.
3. Merge selalu menambah baris baru di antara berkas dan menolak nama yang sudah ada.
4. Tidak ada tombol Merge di menu, seperti Dart.
5. Berkas node yang dapat dijalankan bertanya dulu (keputusan 3 bagian 5).

## 10. Belum bisa saya uji

Editor asli (Notepad++, VS Code, Zed, Neovim, Wireshark) dan aplikasi bawaan Windows: hanya lewat
peluncur palsu dan, bila terpasang di PC ini, uji manual Anda. Kemampuan `Editor` untuk 10 MiB
teks: diukur di langkah 2.

## 11. Settled while building 4A

- The question before running a downloaded program applies where the file goes to the default
  application (`exe`, `msi` and the like); `bat`, `ps1` and other scripts open as text in the viewer
  and are not run.
- `o` and `v` on a folder or `..` do what `Enter` does.
- The viewer is a plain text area (no syntax colours, no line numbers); a file with CR LF line
  breaks only is edited with LF and written back with CR LF.

## 12. Part 4B: Compare (`=`)

Built from `file_explorer_view.dart` (`_initiateCompare`, `_openCompare`, the menu), `text_diff.dart`
(397 lines) and `file_explorer_compare_dialog.dart` (647 lines), commit `eec7d17`.

### 12.1 What the user does

- `=` (no Ctrl; `Ctrl+=` stays the zoom): two files marked compare with each other, the one marked
  first on the left. One file with no pick becomes the pick: "Selected '<name>' for compare. Press =
  on another file to compare." (success). One file with a pick on another file compares with the
  pick (pick on the left). Pressing `=` on the pick itself picks it again. The pick survives other
  folders, panes and nodes until replaced.
- Refusals (status, as Dart): "Compare works on files, not folders.", "No file selected to compare.",
  "Select exactly two files to compare.", "Select a single file to compare."
- Menu (files only, at most two): `Compare Selected` (two, `=`), `Compare with '<pick>'` (one, a
  pick on another file, `=`), `Select for Compare` (one; shows `=` when there is nothing to compare
  with). A divider before and after, between Extract and Delete (Extract and Compress come in 4C).
- Help rows: `=` "Compare Selected".
- A file over 20 MiB is refused: "'<name>' is too large to compare (<size>, limit 20.0 MB)."
  Status while reading: "Comparing '<a>' with '<b>'...". A read error: "Compare failed: <error>".
- A NUL in the first 8000 bytes of either file is binary: status "Binary files are identical." /
  "Binary files differ." and the notice `BINARY FILES` (the same text and three detail lines as
  Dart: the two locations with sizes). No compare view.

### 12.2 The engine (`nexus-core/src/files/diff.rs`, no UI)

A faithful port of `computeTextDiff`: lines split on CR LF, CR or LF (a BOM is dropped, a last empty
line is dropped), tabs expanded to 4 columns, lines compared after `trim()` when "ignore
whitespace" is on (the default), linear-space Myers by bisection with a 5 s limit (then a coarse
result with `timed_out`), a change block of deletes and inserts paired row by row (`modified`),
the rest `removed` / `added`, a character diff inside each pair (50 ms limit, whole-line mark above
2000 characters, equal islands of two characters or fewer between two changes folded in), hunks,
counts, `text_equal`, and the line ending of each side (`CRLF`, `LF`, `CR`). Tests are the Dart
cases plus: empty sides, a side with only a final newline, a 10 000-line file with one change, an
expired limit, tabs, a BOM.

### 12.3 The dialog

- Size: the window less 32 px each way, at least 600 by 400. Title `<left> ↔ <right>` (not changed to
  title case), icon compare arrows.
- Toolbar: the summary ("Comparing…", "Compare failed: …", "No differences", "No differences
  (ignoring whitespace and line endings)", "No differences (line endings or final newline
  differ)", or "N change(s)  ·  k of N    +added  −removed", plus "(diff took too long; showing
  a coarse result)"), the `Ignore whitespace` toggle, `Swap Sides`, `Previous Change (Shift+F7)`,
  `Next Change (F7)`. `Alt+Down` / `Alt+Up` also step. It opens on the first change.
- Locations row: `<node>: <path>` of each side and its line ending.
- Body: two columns with line numbers (a `−` or `+` mark on changed rows), 19 px rows, 12 px
  monospace, Dart's colours (removed red, added green, stronger on the changed characters, filler
  stripes where a side has no line), lines clipped at 5000 characters with "… N more characters",
  and the overview strip (14 px) with the changes and the shown window; a click or drag on it jumps.
- `Esc` closes. The diff is computed off the UI thread; an answer of a computation that was
  replaced (by Swap or the toggle) is dropped.

### 12.4 Differences from Dart

1. Reading is bounded twice: by the size of the entry and by the bytes read (20 MiB), so a file that
   grew after the listing is still refused.
2. Both sides scroll vertically together (one list); horizontal scrolling is shared by the two
   sides (Dart scrolls each side on its own).
3. The diff is always computed off the UI thread (Dart does so above 200 KB).
4. If the pane's marks do not keep the order they were made in, the left file is the upper row;
   `Swap Sides` turns them round either way.
5. Bytes that are not UTF-8 are shown as U+FFFD, as Dart does (a compare never writes anything).

### 12.5 Not testable by me

The look against the running Dart app, and a compare of files on a real F5 (read through
`run util bash`).

### 12.6 Order

Core engine and tests; reading bytes of a node; the compare flow (marks, statuses, binary notice,
menu, help row); the dialog; tests with files in a temp home; README and visual ledger; independent
review; fixes; tests, clippy, release build, smoke, screenshots; report with merge / PR / keep.

### 12.7 Settled while building 4B

- A node file is counted on the bytes read (a device or a file that grew is refused), not only on
  the size `seen` gave.
- A file with more than 1 000 000 lines is refused ("'<name>' has too many lines to compare
  (limit 1000000)."): every row of the view is a value in memory.
- Files that are equal as text but differ in bytes outside UTF-8 say so: "No differences in the
  text (the bytes differ outside UTF-8)".
- The character diffs of all paired lines share one budget (twice the line limit); past it the
  rest of the pairs are marked whole and the "took too long" note shows.
- The strip at the right is drawn as one mark per run of pixels.
- Not done: a diff that is replaced (Swap, toggle) or whose dialog was closed is not stopped; its
  answer is dropped.

## 13. Part 4C: Compress (`z`) and Extract (`x`)

Built from `archive_commands.dart` (620 lines), `file_explorer_service.dart` (`compressRemote`,
`extractRemote`), `file_explorer_view.dart` (`_initiateCompress`, `_initiateExtract`, the menu, the
status bar) and the Settings dialog, commit `eec7d17`. Two corrections to section 3: the Compress
format in Settings has two values only (`tar.gz`, `zip`; section 3 listed five), and Extract reads
five kinds (`.tar.gz` `.tgz`, `.tar.bz2` `.tbz2` `.tbz`, `.tar.xz` `.txz`, `.tar`, `.zip`).

### 13.1 What the user does

- `z` (also the menu row `Compress...`, with ` (N items)` for several) on the marked rows or the
  cursor row, never `..`. A dialog `COMPRESS`: "Archive '<name>' as (tar.gz, change in Settings):"
  or "Archive N items as (...)", filled with the suggested name: for one item its name without the
  last extension (a folder: whole), for several the name of the current folder (`archive` at a
  root), plus `.tar.gz` or `.zip`, made unique as `name (2).tar.gz`.
- `x` (menu row `Extract Here`, only for one file whose name ends in an archive suffix; a suffix
  alone, like `.zip`, is not an archive name). A dialog `EXTRACT`: "Extract '<archive>' into new
  folder:", filled with the name without the suffix, made unique as `name (2)`. The folder is new:
  an existing name is refused.
- The name goes through the new-name rules of section 2 (no `/` or `\`, not `.` or `..`, not empty,
  not one that exists in the folder); a refusal is the status "Compress failed: <why>" /
  "Extract failed: <why>".
- Statuses (as Dart): "No item selected to compress.", "No archive selected to extract.", "Select a
  single archive to extract.", "'<name>' is not an archive (tar.gz, tgz, tar, tar.bz2, tar.xz,
  zip).", "A compress or extract is still running.", then "Created archive '<name>'." /
  "Extracted '<archive>' into '<folder>'." (success) or "Compress failed: <error>" / "Extract
  failed: <error>" (error). After success the pane lists again with the cursor on the new item.
- One job at a time on the page. While it runs the status bar shows, instead of the status text,
  a 120 px bar (indeterminate until a total is known), "<Compressing|Extracting> '<name>'  ·  N%  ·
  done/total items  ·  size / size" and the entry being handled at the right. The page stays usable.
- Menu: `Compress...` (shortcut `Z`) with a divider before it; `Extract Here` (`X`) after it; then
  the compare rows of 4B. Help rows: `z` "Compress", `x` "Extract".
- Settings, File Explorer: a section COMPRESS FORMAT with two tiles, `tar.gz` ("Built into every
  Linux server") and `zip` ("Opens on any Windows; needs zip on servers"). The value is already
  stored (`file_explorer_archive_format`); only the control is new.

### 13.2 The engine (`nexus-core/src/files/archive.rs`, no UI)

- Pure parts, ported with Dart's tests: suffix to kind, base name, unique name, default archive
  name, quoting for a POSIX shell, `./` in front of a name that starts with `-`, the commands for a
  node (compress, extract, the probe for entry count, bytes and GNU tar checkpoints), the parsing
  of verbose lines of tar, bsdtar, zip and unzip, the progress tracker (by bytes, by entries, by
  tar checkpoints, the last 1% held back until the end), the exit-status marker and the text of a
  failure ("'zip' is not installed on this node.").
- On this computer: compress and extract of `tar.gz`, `tar` and `zip` with the crates already in
  the tree (`tar`, `flate2`, `zip`), entry by entry, so progress and the failure text are exact and
  no program is needed. `tar.bz2` and `tar.xz` are extracted with `tar.exe` (bsdtar, in
  System32 since Windows 10 1803), run without a shell, its entry lines as progress; without it:
  "tar.exe was not found. It ships with Windows 10 version 1803 and later." These crates are not
  the unused `create_zip` / `extract_tar_gz` of `service.rs` (no progress, no clean-up, `unwrap`
  on names); those are left alone.
- On a node: the commands of Dart (`tar -cz`, `zip -r`, `tar -x*`, `unzip -o`) with a verbose
  stream and the `__NEXUS_RC__` marker, over `open_exec` (the output arrives as it is printed).
  GNU `tar` checkpoints for bytes on tar.gz when the probe says they exist.

### 13.3 Differences from Dart

1. **No half-made result under the final name.** Local: written to `<name>.<pid>-<n>.nexus-part`
   in the folder and renamed when complete. Node: the tool writes to the same kind of part name and
   `mv` puts it in place after the tool ended with 0. Dart writes to the final name and deletes it
   on failure, so a killed run (or a lost connection) leaves a truncated archive that looks real.
   An archive name that appears meanwhile is not overwritten ("'<name>' already exists.").
2. **Extract is checked on this computer.** An entry that would land outside the new folder (`..`,
   an absolute path, a link that points out) is refused with the entry's name and the folder
   removed, instead of relying on the tool. On a node the tool decides (GNU tar and unzip strip a
   leading `/` and refuse `..`), as in Dart.
3. **The folder made by Extract is removed whole on failure only if this run made it**, as Dart
   (`mkdir` without `-p`); stated here because the test must prove it.
4. **A node archive of a name that starts with `-`** is handled by `./` (as Dart); a name with
   a newline or a quote is quoted, never put in a shell as it is.
5. **A job is part of what keeps the window from closing.** Closing the window or the tab with a
   job running asks first, like a transfer under way (Dart closes without asking).
6. **Not done** (as Dart): no cancel button, and no queue. The job of a closed tab runs to its end.

### 13.4 Not testable by me

The look of the status-bar bar and the Settings tiles beside the Dart app; `tar.exe` and `zip` /
`unzip` of a real F5 and of other nodes (only a fake node that answers the commands); bsdtar
output of every Windows build. The fake node of section 3 runs the commands with `sh` for tar.gz
and tar; zip needs `zip` on the machine of the test and is skipped with a message when it is not
there.

### 13.5 Order

Core engine and tests (names, commands, parsing, tracker, local tar.gz / tar / zip, safety of
extract, part-and-rename, node commands against the fake node); the job on the page (statuses,
dialogs, status-bar progress, one at a time, reload with the cursor, quit guard); menu, help,
Settings tiles; README and visual ledger; independent review; fixes; tests, clippy, release build,
smoke; report with merge / PR / keep.

### 13.6 Decisions for you

1. Compress and Extract on this computer use Rust crates, not `tar.exe`, except `tar.bz2` / `tar.xz`
   (Dart uses `tar.exe` for all). Reason: exact progress and errors, no dependency; cost: two paths.
2. The part-and-rename write (difference 1) and the extract check (difference 2).
3. The quit guard for a running job (difference 5).
4. No cancel (as Dart). Say so if you want one; on this computer it is cheap, on a node it can
   only close the channel and the tool may run on a while.

Approved by the owner 2026-12-18: all four.

### 13.7 Settled while building 4C

- The help rows are Dart's words: `z` "Compress Selected" and `x` "Extract Archive" (13.1 said "Compress" and
  "Extract"), after `o/v`.
- The quit question is asked for the window (close button, Alt+F4, and Ctrl+Q's sentence), not for a tab: a job
  belongs to the page, as a transfer does, and closing a tab leaves it running (13.3, 5 and 6).
- The format is part of `Prefs` (`archive`) and is written with the other `file_explorer_*` values; the dialog
  reads the stored value each time `z` is pressed.
- The node commands run in a subshell (`( ... ) 2>&1; echo "__NEXUS_RC__$?"`), not in braces: Dart's `exit` in
  them would end the shell before the status was said. They are run for real by `sh` and `tar` in
  `tests/archive_shell.rs` (skipped when the machine has none); the fake node only says what it is told.
- On this computer a name inside an archive is refused if it is empty, absolute, goes up with `..`, has `\`,
  a control character, `: * ? " < > |`, ends with a dot or a space, or is a device name (`CON`, `NUL`, `COM1`, ...);
  a link must lead to a place inside the folder, and a zip link is refused.
- Found by the independent review and settled: a tar link may not lead through a link made earlier in the same
  archive (`a/b` -> `..`, then `x` -> `a/b/..`), nor may a hard link name one; a run that panics still removes its
  part file or new folder (drop guard); on a node the status marker is made for each run (a file called
  `__NEXUS_RC__0` cannot fake the end) and a dangling link at the archive name counts as taken; a zip part name that
  starts with `-` is quoted as `./-name`. Not done, on purpose: the check-then-rename gap on the archive name (a
  file created in those milliseconds is replaced, as `mv` does anywhere), and a cut connection during a remote
  Extract leaves the folder (the quit question warns; Dart does the same).

## 14. Part 4D: the terminal beside a pane, and "open this folder in the other pane"

Read from `explorer_cli_controller.dart`, `explorer_cli_connection.dart`, `explorer_cli_pane.dart`,
`file_explorer_view.dart` (`_openCli`, `_mirrorToOtherPane`, `_buildPaneSlot`, `handleCliShortcut`,
`_refuseWhileCli`) and `main_screen.dart` (commit `eec7d17`).

The open question of section 3 is answered: the Dart controller calls `SshService.registerConnection`,
but nothing sets `onConnectionCreated`, so these terminals **never appear on the Nexus page**. They are the
File Explorer's own.

### 14.1 What the user does

- **Open this folder in the other pane** (arrow button in each pane's header, `arrow_forward` on the left
  pane and `arrow_back` on the right, tooltip as Dart's): the other pane opens the folder of this pane and
  the view goes to two panes. Two nodes (or two local panes) keep their own source, so the same path can be
  compared on both; a local path means nothing on a node, so then the other pane takes this pane's source too
  (`mirrorTarget`). The other pane starts reading at once; this pane stays the active one.
- **CLI** (`terminal` icon button, tooltip "CLI here, in the other pane's folder", next to the arrow): this
  pane is covered by a terminal that opens in the folder of the pane beside it, and the view goes to two
  panes. The file pane is not unmounted: it comes back, as it was, with `Files`.
  - A terminal for that folder that is already open is brought forward; else a new tab is made. A local pane
    gets this computer's shell, started in the folder. A node gets an SSH shell to the same node (a saved
    session brings its keys, algorithms and jump; a typed host uses what was typed), and after every login
    the shell is sent `cd -- '<folder>'` (so a restart lands back in the folder too).
  - The strip over the terminal (36 px): a tab per terminal (a dot green while connected, the folder name,
    `x` to close; right button: `Duplicate`, `Close`), `+` ("New tab in the folder of the file pane"), and
    `Files`. Hiding the terminal keeps the sessions running.
  - There is one terminal at a time: the CLI button, and the arrow, are not shown while it is.
  - While the terminal has the keyboard: `Ctrl+T` / `Ctrl+Tab` (`Shift` backwards) step through its tabs
    and `Ctrl+W` closes the tab, instead of acting on the File Explorer's tabs. A click on a file pane gives
    the keyboard back to the files.
  - `Tab` (switch pane) does nothing while the terminal is shown. Copy, move, drag and paste, which need the
    folder of the other pane, are refused with "The other pane is a terminal. Click Files there first.".
  - A shell that ends by itself (`exit`) takes its tab with it; a lost connection keeps the tab, with the
    end screen, so the error stays readable. With the last tab gone the file pane comes back. The Settings
    value "close the tab when the connection ends" also closes it, as on the Nexus page.
  - Closing the File Explorer tab (or the window) closes its terminals.

### 14.2 The engine

- `nexus-core` `Workspace::open_explorer_shell(target, dir, size)`: a session like the Nexus page's, made from
  a node target and a folder instead of a saved profile. It is **not** in `open_sessions()`, not in what the
  sessions dialog or the session restore list, and has no tab on the Nexus page; it is closed with the
  workspace (`close_all_and_flush`) and by `close_session`.
  - Local: `spawn_local` gets a start folder (the child's current directory).
  - Node: `spawn_ssh` with the node's `SshSpec`; on every `Connected` the `cd` is written.
  - Logging as Dart: none for the local shell; a saved session as its profile says; a typed host per the
    "automatic session logging" setting.
- `nexus-app`: `explorer/cli.rs`: the terminals of a page (`Vec<SessionId>`, the active one, whether shown,
  which side), the strip, and one `TerminalView` per tab (the one of the Nexus page, so colours, zoom, find,
  copy, paste, the end screen and the log badge are the same). `page.rs`/`view.rs`: the two buttons, the
  covered pane, the refusals. `shell/root.rs`: `Ctrl+T`/`Ctrl+Tab`/`Ctrl+W` ask the page first.
- New icons: `Terminal` is there already; the arrows are added if missing.

### 14.3 Differences from Dart

1. The terminals are made by the workspace and drawn by the same terminal view as the Nexus page; Dart does the
   same with `SshTabView`. Nothing to a user.
2. Dart's `cd` is typed into whatever the shell is, an F5's `tmsh` included, where it fails. Kept as is (a
   parity port); the ledger says so.
3. Quit: the window does not ask because terminals are open (Dart does not either); they are closed with it.

### 14.4 Not testable by me

The look beside the Dart app; a real F5 and a real jump host; ConPTY of the user's own shells (`pwsh`, WSL);
the keyboard of a real terminal program in the pane (`vim`, `htop`). The fake node and the local `cmd` cover the
logic: the folder, the `cd` after login and a restart, closing, the keys.

### 14.5 Order

1. `nexus-core`: start folder of the local shell, `open_explorer_shell`, the flag that keeps it out of the lists,
   `cd` on every login, tests (local shell in a temp folder; fake node for the `cd`).
2. `nexus-app`: the arrow button (`mirror`) with its tests (needs no terminal).
3. The CLI state, strip and covered pane, the button, the refusals.
4. Keys (`Ctrl+T`, `Ctrl+Tab`, `Ctrl+W`, `Tab`), the end of a session, close of the page.
5. README, visual ledger, clippy, full tests, independent review, release build and smoke.

### 14.6 Decisions for you

1. **The terminals stay off the Nexus page** (as Dart, where nothing registers them there), and the window does not ask
   before it closes them. The alternative is a question like the one for transfers; it would differ from Dart.
2. **The arrow button ("open this folder in the other pane") is part of 4D**, since the row of the plan names it
   and it needs no terminal.
3. **The local shell starts in the folder** (no `cd` typed), and a node gets the typed `cd` (as Dart), also where
   it cannot work (tmsh).

Approved by the owner 2026-12-19: all three.

### 14.7 Settled while building 4D

- Dart's refusal (`_refuseWhileCli`) is only for copy and move, not for drag, paste, merge or compare; so is ours
  (14.1 said "copy, move, drag and paste").
- The terminal pane is drawn in place of the pane's element; the file pane's state (listing, filter, cursor) lives
  in the tab, so it is as it was when `Files` brings it back.
- The shell of a typed or saved node is made from the pane's own node (`NodeTarget::Ssh` with its `SshSpec`), not
  from a saved profile; the label is the folder, a duplicate is `<label> (<n>)`, as Dart.
- A remote folder whose name has a control character is not sent as a `cd` (the line is typed into the shell, and
  a Ctrl-C or Enter in a name would end the line early); the shell then opens in the login folder.
- The keyboard: the page is asked first for every key (the root handles keys in the capture phase), and while a
  terminal has it only `Ctrl+T`, `Ctrl+Tab` and `Ctrl+W` are the page's. When the terminal that had the keyboard
  ends by itself, the next terminal takes it (or, with none left, the files); a terminal of a tab behind never takes
  it. A click on a file pane gives it back only when a terminal had it, so a click into the filter field keeps it.
- Found by the independent review and left as they are: the strip does not scroll the selected tab into view
  (many tabs); a `LogFailed` of a typed host's terminal shows no toast (Nexus labels come from `open_sessions()`);
  a local folder that no longer exists makes the shell fail to start with the OS error, without falling back to
  another folder.

## 15. Windows toast notifications for file transfers

Read from `transfer_notifier.dart` (with its test), `main_screen.dart` (wiring) and `settings_screen.dart`
(`File Transfers` section), commit `eec7d17`. Dart uses the `local_notifier` plugin.

### 15.1 What the user sees

- **When:** only while the window is in the background (not the active window, or minimized): in front, the
  transfer bar already says it all. Nothing is shown when the setting is off. Cancelled jobs never notify.
  - A **completed** job that was under way for at least 10 s of active time (pauses do not count): title
    `Transfer complete`, body the job's result line (`Copied 3 item(s) to <place>`).
  - A **failed** job, however short: title `Transfer failed`, body `Copy failed: <error>`.
  - A job **paused on a name conflict** (at most once for each conflict): title `Transfer needs your decision`,
    body `File 'a.txt' already exists in <place>. Choose Replace, Keep both or Skip in the transfer bar.`
    (`Folder` for a folder).
  - Jobs that finish within 2 s of each other are **one** notification: `<n> transfers complete`, or
    `<n> transfers finished, <k> failed`; the body is up to three result lines, each with `• `, then
    `+<m> more`.
- **A click on the toast** restores the window if it is minimized, shows it and gives it the focus.
- **Settings** (`File Transfers`, between `Startup & Sessions` and `Keyboard Shortcuts & Assistance`): a check box
  `Desktop notifications for file transfers` with the note `Only while NexusFX is in the background: when a
  copy/move longer than 10 s finishes, any transfer fails, or a name conflict needs your decision.` The value is
  `transfer_notifications` in `settings.yaml` (on by default; the engine already reads and writes it). The Rust
  Settings page has no such section yet, and a test says so; it changes.

### 15.2 The parts

- `nexus-core`: `TransferSnapshot` gets `active_elapsed` (the job's active time; it has `active_elapsed()` inside
  already). A pure `files/transfer/notify.rs`: the rules above as a state machine that takes the events (a job
  finished, the conflicts now pending, the setting, whether the window is in front) and says which notifications to
  show and when to flush the 2 s batch. No clock of its own, no UI: tests drive it with fake time.
- `nexus-app` `shell/notify.rs`: watches the workspace's transfer events, owns the 2 s timer, asks the window
  whether it is in front, and hands each notification to a `Toaster`. `Toaster` is a small trait: the real one
  talks to Windows, tests have a fake that records what it was told.
- The real `Toaster` (`shell/toast_windows.rs`, Windows only): WinRT `ToastNotificationManager` through the
  `windows` crate, which the window library already uses, with the features it already builds
  (`UI_Notifications`, `Data_Xml_Dom`, `Win32_UI_Shell_PropertiesSystem`): no new crate is downloaded. The text goes in
  as XML text nodes, never as markup. Clicks come back to the app on the `Activated` event of the toast while the
  app runs.

### 15.3 Differences from Dart

1. No `local_notifier`: the same toast is made directly (15.2).
2. "In the background" is the window not being the active window (gpui's `is_window_active`), which is also true for
   a minimized one; Dart asks `isMinimized` and `isFocused`. When it cannot be told, nothing is shown, as Dart.
3. A toast is shown in the app's name `NexusFX` with the app's icon (Dart: the plugin's own).

### 15.4 Not testable by me

That a toast really appears on the screen (Focus Assist, "Do not disturb", the user's notification settings), the
look of it, and that a click brings the window forward from another application. The logic is tested without
Windows: the rules, the batching, the setting, the window check, the XML text; the Windows call itself is only
built and called once in a manual run, which I cannot see.

### 15.5 Order

1. `nexus-core`: `active_elapsed` in the snapshot; the pure rules in `notify.rs`, with tests.
2. `nexus-app`: the driver `shell/notify.rs` with a fake `Toaster`: tests for the window, the setting, the batch,
   the conflict once, a dropped window or workspace.
3. The Windows `Toaster`: the shortcut and the toast; tests for the XML (escaping) and for the shortcut file in a
   temp folder; no toast in any test.
4. The Settings section and its tile; the test that said it was absent now says where it is.
5. README, visual ledger, clippy, full tests, an independent review, release build and `--smoke`.

### 15.6 Decisions for you

1. **A Start-menu shortcut is made when the first toast is shown**, as Dart does: Windows shows toasts of a program
   that is not installed only when a shortcut with the program's id exists. It is `NexusFX-rs.lnk` in your
   Start-menu programs folder (not `NexusFX.lnk`, so it never takes the place of the Dart app's), and the id is
   `NexusFX.Rs`. Nothing is made until the first toast, tests never make one in a real folder, and the shortcut is
   not removed by the app (a note in the README says where it is).
2. **The toast is made with the `windows` crate directly** and not with a notification crate.
3. **No "send a test notification" button**: Dart has none, and this app adds no control Dart does not have.

Approved by the owner 2026-12-19: all three.

### 15.7 Settled while building the notifications

- The shortcut is made at the first toast that finds it missing, and a failure is tried again at the next toast
  (Dart clears its setup on an error too). The process's own app id is not set: the toast takes the id directly.
- Texts are cleaned before they go in: characters XML 1.0 refuses become `U+FFFD`, a title is cut at 200 and a body at
  1000 characters with `…`. Dart passes them to the plugin as they are.
- A click works while the app holds the toast (the last 16). A click on an old entry in the Action Center after its
  object is gone may do nothing; the shortcut has no activator, and I could not test it. Listed in the visual ledger.
- A shortcut with the right target is kept even if its app id was lost by an edit of another tool (not repaired).
- Left on purpose: a conflict on the same destination name of the same job that is settled and raised again before
  the app sees the list between (the user just acted in the window, so no toast is wanted).
- The shortcut folder is the real `%APPDATA%`; no test or `--smoke` path reaches it (the test toaster is silent).


## 16. Keyboard Shortcuts (F1)

Read from `keyboard_shortcuts_dialog.dart` (105 entries, 1082 lines), `main_screen.dart` (`_handleKeyEvent` F1 and
Ctrl+/, `_showKeyboardShortcutsDialog`, the palette action), `command_palette.dart` and `settings_screen.dart`
(`Keyboard Shortcuts & Assistance`), commit `eec7d17`. The list is a fixed table in the source, not built from the
bindings.

### 16.1 What the user sees

- **Opened by:** F1, or Ctrl+/ (no Shift, no Alt), anywhere in the app while no dialog, menu or palette is open
  (Dart's global handler skips when a modal route is on top); the palette entry `Show Keyboard Shortcuts` with the
  subtitle `All shortcuts for navigation, terminals, sessions and explorer (F1)`, first among the commands after the
  sessions; and the button `View Shortcuts (F1)` (keyboard icon, 11 px) of a new Settings section.
- **Settings, Keyboard Shortcuts & Assistance** (after File Transfers, before Export / Import Sessions, 24 px
  apart): a line with the title `View All Keyboard Shortcuts` (12 px), under it `See shortcuts for navigation, terminal
  workspace, sessions, and explorer` (11 px, muted), and the outlined button at the right.
- **The dialog:** 1080 x 640 (shrunk to fit the window as the app's other dialogs are), dark card `#181818` (adaptive)
  with an 8 px radius, a 1.2 px border in the input-border colour and a shadow.
  - Title bar, 44 px: keyboard icon (18 px), `Keyboard Shortcuts` (13 px, monospace, medium), a `x` button with the
    tooltip `Close` at the right. Dragging the bar moves the dialog, a double click puts it back; Escape closes it.
  - Search row: a 34 px field with a search icon and the hint `Type to search in keybindings`, a clear button while
    there is text, and at its right a 32 px box with a keyboard and a filter icon (which do nothing, as in Dart). The
    field has the focus when the dialog opens.
  - Table header, 32 px: `Command`, `Keybinding`, `When`, `Source` (bold, 12 px).
  - Rows, 7 px above and below, alternating `#181818` / `#1C1C1C`: the command, the keys as key caps with a `+`
    between them (the strip scrolls sideways when too long), the `when` text in grey, the source in green for
    `Smart-E HE`, blue for `Google Antigravity`, grey for the others.
  - The search keeps the rows in which the query (lower-cased, trimmed empty = all) is part of the command, any key,
    the `when` or the source.

### 16.2 The parts

- `nexus-app`: `shortcuts_help.rs` holds the table (`ShortcutEntry { command, keys, when, source }`) and the filter,
  both pure and tested; `shell/shortcuts_dialog.rs` draws it with the app's modal and dialog-move helpers; the root
  routes F1 and Ctrl+/ (`GlobalAction::ShowShortcuts`), the palette gets `PaletteEntry::ShowKeyboardShortcuts`, and the
  Settings page gets the section. No change in `nexus-core`.
- The table is copied from Dart's text, entry by entry, and each entry is checked against this app's code at build
  time (16.3).

### 16.3 Differences from Dart

1. **Which rows.** The Dart table is not honest about the app: 26 rows (`Accept Inline Completion`, `Add Cursor Above`,
   `Browser: ...`, source `System` / `Google Antigravity`) are editor and browser bindings copied from another program,
   about 41 are for Runbooks, which this app has not, and a few are for keys this app does not take yet. Following the
   rule of this port (nothing is shown until it works) only rows whose key does what the row says here are shown, each
   checked in code and listed in the plan; the texts, key names and sources of those rows are Dart's. Rows for the
   features built later are added with them.
2. **F1 in the File Explorer.** In Dart the global handler runs first and returns true, so F1 opens this dialog even
   there, and the Explorer's own help opens by `?` and by its help button (whose tooltip says `[F1/?]`). This app has
   today F1 open the Explorer's help. It follows Dart: F1 opens this dialog everywhere; `?` and the button keep opening
   the Explorer's help; its tooltip stays as Dart's.
3. The monospace face is the app's (Dart's `Courier` is not on every machine).
4. The row `File Explorer: Help / Shortcuts | F1` stays as Dart has it, though F1 now opens this dialog (as in Dart,
   where it did so too).

### 16.4 Not testable by me

The look beside the Dart app (colours, row height, key caps, the title bar), the font, and Ctrl+/ on keyboard layouts
where `/` is not a plain key. Logic is tested: the table, the filter, the keys and when they apply, the palette
entry, the Settings button, drag, Escape and focus.

### 16.5 Order

1. The table and the filter (`shortcuts_help.rs`), with the check of each row against the code.
2. The dialog and its open / close / drag / search tests.
3. F1 and Ctrl+/ in the router (with the File Explorer change) and the palette entry.
4. The Settings section and its button; the test that lists absent sections drops it.
5. README, visual ledger, clippy, full tests, an independent review, release build and `--smoke`.

### 16.6 Decisions for you

1. **Only the rows that work** (about half of Dart's 105), as in 16.3 item 1, or **all 105 as Dart shows them**,
   including the Runbook rows and the editor ones. I recommend the first.
2. **F1 opens this dialog in the File Explorer too**, as Dart does (16.3 item 2).
3. **The Settings section appears** with its button, as Dart (the test that says it is absent changes).

Approved by the owner 2026-12-19: all three.

### 16.7 Settled while building the shortcuts

- Rows: 30 of Dart's 105, by Dart's number: 1-4, 6-11, 17-20, 54, 56, 83-90, 92-97. Row 22 (`Runbook: Focus Terminal`,
  Alt+H) is left out too: the key works on the Nexus page but its row says Runbook. Each kept global and terminal row is
  tied to the router / terminal key code by a test, so a row cannot outlive its key.
- The dialog sits in the app's shared draggable frame (38 px title bar with the keyboard icon, `Keyboard Shortcuts`,
  the close button), not Dart's own 44 px bar; the body (search row, table header, rows, key caps, colours, flex
  4:3:4:2 in the header and 4:3:5:2 in the rows as Dart has them) is Dart's. It is at most 1080 x 640.
- F1 takes any modifiers (as F11), `Ctrl+/` only without Shift and Alt. The File Explorer's own help is `?` (Shift+/)
  and its help button, whose tooltip keeps Dart's `[F1/?]`.
- `ShowKeyboardShortcuts` is the first palette command after the sessions; Dart's `New NexusFX Window`, which would
  follow it, is not built.
- The Settings tile is 72 px high at least (a two-line `ListTile`) and its outlined button is the 11 px label / 14 px
  icon button in the input-border colour; whether Dart's is exactly that is on the visual list.
- Two icons are new: `keyboard.svg` and `filter_list.svg` (Material, Apache-2.0).

- Found by the review: the row `Nexus: Switch to SSH Tab 1-9` (`Alt 1-9`) is Dart's text, and in Dart too Alt+1..4
  are the app's page keys first, so a tab 1..4 needs Shift. The row stays as Dart has it (a test pins both facts).
  The `when` of `File Explorer: Help / Shortcuts` (`fileExplorerFocus`) and of `Quick Search Nodes` (`global`, not on
  the File Explorer page) are Dart's words and stay. The Keybinding column scrolls sideways when the caps do not fit.

## 17. Runbooks (the Nexus Notebook sidebar)

Status: design, written 2026-12-19, waiting for the owner. Dart reference `eec7d17`, unchanged.

### 17.1 What Dart has

The Nexus page has a **right sidebar** (`InteractiveRunbookSidebar`, about 4,800 lines in six files, plus
`notebook_markdown.dart`, `script_cell_widget.dart`, `runbook_target_picker.dart`,
`floating_send_progress_dialog.dart`, `nexus_screen_runbook.dart`). It slides over the terminals; `Ctrl+Shift+B`
shows or hides it, `Alt+L` focuses it (opening it first), `Alt+H` gives the keyboard back to the terminal.

- **Files tab.** A tree of the runbook folder (Settings, else `Documents\NexusFX\nxnb`). It lists `.nxnb`, `.md`,
  `.markdown`, `.docx`, `.sh`, `.bash`, `.txt`, `.conf`, and skips an `images` folder that holds no notebook. Toolbar:
  new file, new folder, choose folder, collapse all, refresh. `Ctrl+X`, `Ctrl+C`, `Ctrl+V`, `F2`, `Delete`; a delete
  asks first. A file opens as another tab of the sidebar.
- **Document tab.** The file as blocks: heading, text, script cell (`PlaybookDocument`, already in
  `nexus-core/src/runbook`). Text renders as Markdown (headings, lists, task boxes, quotes and callouts, tables,
  images, rules, code spans, links) when "render markdown" is on. A block is selected by click or arrow keys, edited in
  place, inserted above or below by hover pills, deleted with undo (`_DeletedBlockHistory`). `Ctrl+S` saves,
  `Ctrl+F` finds in the blocks, `Esc` closes the find bar. Images are pasted or inserted into an `images` folder
  beside the file. A zoom chip steps the notebook zoom.
- **Script cell.** A code editor with a header: the target chip, the last run ("sent to X at HH:MM"), a Run button,
  and a hover bar. `Ctrl+Enter` / `Shift+Enter` run the selected lines, or all of them.
- **Targets.** A notebook has a target and a cell may override it. The picker offers `Broadcast` (the nodes of the
  Command Pane), `Active Tab`, and each open session. A cell with no target runs on the Command Pane.
- **Running.** Each non-empty line is sent to the target tab(s) and the run waits for the shell prompt (up to 15 s a
  line) before the next one. With several tabs the lines go one tab after the other, or at once in parallel mode.
  Settings: "Show send progress" dims the window with a progress dialog that can cancel and may close itself after a
  delay; off, the cell shows a spinner and then when and where it was sent. A disconnected target stops the run with
  the host name in the message.
- **Notebook Typography** (Settings): fonts and sizes of headings, text and code, line height, column width, and the
  zoom. The Settings section "Runbooks" holds the folder row and "Show send progress".

### 17.2 What Rust has, and what it lacks

Has: `nexus-core::runbook` (the block model, the Markdown/script/docx parser and writer, tested); the settings
fields `runbook_folder` and `nexus_runbook_show_send_progress` / `auto_close` / `auto_close_delay`, and the notebook
typography fields; `paths.default_runbook_dir`; `Workspace::send_command` (writes a line and logs `[CMD]`) and
`subscribe_output`; the Nexus page and its tabs; the gpui text input; image loading in the app.

Lacks: **the sidebar, the file tree, the document view, the Markdown renderer, the script cell, the target picker,
the run engine, the progress dialog, the two Settings sections, the shell-prompt test, and the Command Pane.** The
Command Pane (the broadcast bar, `Ctrl+Shift+Space`, "Synced with Command Pane") is a Stage 2 item that was never
built; `terminal/view.rs` only swallows its key. Dart's default Runbook target is that pane, so this matters (17.6).

### 17.3 Parts

Four parts, each ending in a merge to `master`, like 4A to 4D.

- **R1: the sidebar and reading.** `Ctrl+Shift+B`, `Alt+L`, `Alt+H`; the sliding panel with the Files tab (tree, new,
  delete, cut/copy/paste, `F2`, choose folder, refresh); opening a file as a tab; the read-only document view with the
  Markdown renderer, images, and the zoom chip; the Settings section "Runbooks" (the folder row now, the progress
  tile in R3); the palette and shortcut-list rows that now have a feature.
- **R2: editing.** Selecting, editing and inserting blocks, delete with undo, `Ctrl+S`, find, task boxes, image paste
  and insert, the unsaved marker on the tab, `.docx` and script files saved back.
- **R3: running.** The shell-prompt test (Dart's `_isShellPrompt`, ported as is), the run engine in `nexus-core`
  (lines, waiting, cancel, disconnect), the script cell with its target chip and last-run label, the target picker,
  the progress dialog, and the Settings tile "Show send progress".
- **R4: Notebook Typography.** The Settings section and the typography in the renderer and the cells.

R1 and R2 have no dependence on the Command Pane. R3 does (17.6).

### 17.4 Where it lives

- `nexus-core::runbook`: `prompt.rs` (the prompt test, pure), `run.rs` (the run engine over a small `RunTarget` trait so
  tests use a fake; the real one wraps `Workspace::send_command` and `subscribe_output`), and the tree/clipboard
  helpers that touch only files (`tree.rs`).
- `nexus-app`: `runbook/` with `sidebar.rs`, `files_tab.rs`, `document.rs`, `markdown.rs` (parser to blocks and the
  gpui view), `cell.rs`, `target_picker.rs`, `progress.rs`. The Nexus page owns the panel, as Dart's screen does.

### 17.5 Not testable by me

The look beside the Dart app (the slide, the 14 px bars, block hover pills, callout colours, fonts), `Alt+L` and
`Alt+H` on real focus, pasting an image from the system clipboard, a run on a real F5 or a slow jump host (the
prompt test is a heuristic, in Dart too), and Word files made by Word itself.

### 17.6 Decisions for you

1. **The Command Pane is missing.** Dart's "Broadcast" target and every cell without a target use it. I suggest R3
   runs on `Active Tab` and on named sessions only, with `Broadcast` absent from the picker, and a notebook that
   stores `Synced...` keeps that text when saved (nothing is lost) but runs on the active tab until the pane exists.
   The Command Pane then becomes its own feature after Runbooks. The other way is to build the Command Pane first,
   which is a design of the same size as 4D.
2. **Four parts, merged one by one** (17.3), or one long branch. I suggest four, so each can be checked on screen.
3. **The prompt test is Dart's heuristic as is**, with the 15 s limit per line. It can end a wait too early on an
   odd prompt, as in Dart.
4. **No close guard.** Closing a Nexus tab or the window in the middle of a run just stops it, as Dart does.

Approved by the owner 2026-12-19: all four.

### 17.7 Settled while building R1

- A cut-paste or a rename onto a name that exists is **refused** (Dart replaces the file without a word). A name with
  a path separator or `..` is refused (Dart accepted it). New notebook of an existing name returns the file that is
  there, not overwriting it.
- Images from a URL show the "Image not found" box: the app has no HTTP client, and a notebook that loads from the
  network is a thing to decide, not to copy.
- Showing the sidebar selects the first row, as `focusSidebar` does; a new file or folder goes into the selected folder
  (the root when the empty space was clicked).
- The Settings page gets the **Runbooks** section with the folder row only. `Show send progress` comes with running
  (R3), Notebook Typography with R4: a control is not shown before it works.
- `Runbook: Close Active Tab` is listed with `Ctrl W` only; Dart's `: q` is a vim command of editing (R2).
- The sidebar's width goes through `right_sidebar_width` (clamped 320..1200) as in Dart; the page keeps 400 px for the
  terminals beside the left sidebar. There is no slide animation: this app has none.
- Not modelled: the full-screen exception for the tab keys, because the Nexus page has no session full-screen yet.

### 17.8 Found by the independent review of R1, and settled

Fixed, each with a test: a name with a drive prefix, a stream colon, a character Windows forbids, a trailing dot, or a
device name (`CON`, `NUL`, `COM1`...) is refused for a new file, folder and rename (it would have been created beside the
runbook folder, or not at all); a rename that changes only the case is not a clash; a copy of `FILE.MD` keeps its
extension and case; an extension with a letter that lower-cases differently (the Kelvin sign) no longer panics; a folder
copy skips links and stops at 32 levels, and the "folder into itself" test ignores the case; a line of a hundred
thousand `>` stops nesting at 24 levels; only `http:`, `https:` and `mailto:` links are opened, and an image on a
network path is not touched; deleting a folder keeps the tab that was shown; the width keys step from the width that is
shown.

Left as Dart has them, on purpose: a document is read on the UI thread when it opens, and a tab does not reload when its
file changes on disk (R2 decides this together with saving); a very long line or a table with thousands of cells is
slow to draw (`inline()` is quadratic on one line); the resize drag keeps the saved width even when the window leaves
less room than it.

### 17.9 Settled while building R2 (editing)

- One block is typed in at a time; the others are shown as read (Dart keeps a text field in every script cell).
- A save goes through `<name>.nexus-part` and a rename, so a failed write leaves the old file.
- A file changed on disk since it was read is not written over on the first save (Dart writes over it).
- `:w <name>` never writes over an existing notebook.
- The words after a code fence are kept (```` ```bash ```` stays `bash`); a new cell is written as `sh`.
- As Dart: closing a tab or the app drops unsaved changes without asking; `:q` does not ask either.
- Text blocks and headings have 12 px above and below for the insert bars.

### 17.10 Settled while building R3 (running)

- One run at a time; a second send is refused with a message (Dart can interleave two).
- While a cell is being sent its button stops it (Dart can only cancel from the progress dialog).
- A target with no connected session gives a message. Dart opens the Session Manager and runs on what is picked there;
  that is not built.
- A stopped or failed run is not noted as the cell's last run.
- A run goes on when the sidebar or the notebook tab is closed.
- "Active Tab" is the active tab of the pane with the focus; if it is not connected nothing is sent (Dart takes the
  left pane's tab, else the right one's).
- A held Ctrl/Shift+Enter sends once; a second Enter send within 1.1 s of the last is taken as that repeat. A double
  click on the send button does not stop the run.
