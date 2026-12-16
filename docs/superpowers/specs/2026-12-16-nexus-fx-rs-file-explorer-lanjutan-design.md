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
