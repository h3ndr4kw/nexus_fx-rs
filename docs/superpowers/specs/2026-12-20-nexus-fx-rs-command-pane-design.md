# NexusFX Rust: Command Pane (rancangan)

Status: **disetujui dan dibangun** (tahap A, B, C) pada 2026-12-20. Acuan: `nexus_fx` (Dart) `eec7d17`, berkas
`screens/nexus_screen_command_pane.dart`, `controllers/broadcast_coordinator.dart`,
`services/snippet_manager_service.dart`, `widgets/snippet_dialogs.dart`.

## 1. Maksud

Satu kotak perintah di halaman Terminal yang mengirim perintah ke beberapa sesi sekaligus
(Broadcast), dengan pemilih node, riwayat, snippets, dan konfirmasi untuk perintah berbahaya.

## 2. Tahapan

Tiap tahap bisa dipakai sendiri dan di-merge sendiri.

| Tahap | Isi |
|---|---|
| A | Pane, kotak perintah, pemilih node, Broadcast, konfirmasi perintah berbahaya, riwayat, tombol status bar |
| B | Snippets: pemilih, buat/ubah/hapus, `snippets.json`, `Ctrl+K` |
| C | Runbooks: target `Synced with Command Pane` untuk menjalankan script cell di banyak node |

## 3. Perilaku (mengikuti Dart)

### 3.1 Pane

- Tombol di deretan tab dan `Ctrl+Shift+Space` membuka/menutup; saat dibuka kotak perintah
  mendapat fokus. Pane melayang di bawah terminal, terminal diberi ruang bawah 68 px.
- Menutup semua tab (atau tab terakhir) menutup pane.
- `Enter` mengirim, `Shift+Enter` baris baru (1 sampai 4 baris terlihat). Teks dibersihkan
  setelah terkirim. Tombol Run mati bila teks kosong, tidak ada target, atau sedang mengirim.

### 3.2 Target

- Pilihan: semua, panel kiri, panel kanan, atau pilihan sendiri. Awalnya semua.
- Daftar node bisa dicari; tiap baris menyalakan/mematikan satu node. Di atasnya
  `All nodes (n)` dan `None`.
- Tab baru ikut terpilih bila targetnya semua, atau panel tempat tab itu dibuka.
- Tab yang ditutup dibuang dari pilihan; bila pilihan jadi kosong dan masih ada tab,
  kembali ke semua.
- Tanpa split, target bukan pilihan sendiri berarti panel kiri.
- Hanya sesi yang tersambung yang dikirimi. Bila tidak ada:
  `No connected SSH sessions in <target> to send command.`

### 3.3 Pengiriman

- Baris kosong dilewati. Baris demi baris: tiap baris dikirim ke semua target **bersamaan**,
  dan baris berikutnya menunggu semua target kembali ke prompt (batas 15 detik).
- Memakai ulang `nexus-core/src/runbook/run.rs` (`RunTarget`, `send_and_wait`). Yang ada
  sekarang berurutan per target, jadi perlu ditambah pengiriman bersamaan.
- Log sesi mencatat perintahnya, seperti ketikan biasa.

### 3.4 Perintah berbahaya

Bila ada baris yang cocok, tampil `Run potentially destructive command?` berisi baris-baris
itu dan jumlah node; tombol `Cancel` (fokus awal) dan `Proceed & Execute`. Pola (sama persis):
`rm` dengan `-r`/`-f`; `reboot|shutdown|poweroff|halt`; `init 0|6`; `mkfs`; `dd ... of=/dev/`;
`systemctl stop|disable|mask|poweroff|reboot`; `killall|pkill|kill -9`; `> /dev/sd`; `:(){`.

### 3.5 Riwayat

- Hanya di memori (hilang saat aplikasi ditutup). Perintah sama berturut-turut dicatat sekali.
- Panah atas/bawah tanpa tombol tambahan: atas hanya bila kursor di baris pertama, bawah
  hanya di baris terakhir; turun melewati yang terbaru mengembalikan draf.
- Tombol riwayat menampilkan 15 terakhir, terbaru di atas; perintah banyak baris diberi
  label `n lines`. Belum ada: `No history yet`.

### 3.6 Snippets (tahap B)

- `snippets.json` di folder data Rust (sudah disalin dari Dart saat pertama jalan), bentuk
  JSON sama: `id`, `name`, `description`, `commands`, `modifiedAt`.
- Berkas tidak ada atau kosong: diisi lima snippet bawaan Dart.
- `Ctrl+K` membuka pemilih dengan pencarian dan `New Snippet`; memilih **mengisi** kotak
  perintah, tidak langsung mengirim.
- Berbeda dari Dart: berkas yang gagal dibaca tidak ditimpa. Dart menampilkan bawaan, dan
  penyimpanan berikutnya menghapus isi lama.

### 3.7 Runbooks (tahap C)

- Target `Broadcast` (`Synced with Command Pane`) bisa dipilih untuk notebook atau cell.
- **Berbeda dari Dart:** bawaan tetap `Active Tab`. Di Dart bawaannya Command Pane, sehingga
  satu `Ctrl+Enter` tanpa memilih apa pun menjalankan script di semua tab.
- Baris dikirim ke semua node bersamaan. Berhenti bila salah satu node putus.

### 3.8 Perbedaan kecil lain

- Snippet Docker bawaan memakai `\t` (teks), bukan karakter tab, supaya shell tidak
  melengkapi nama berkas saat dikirim.
- Kotak perintah tidak dikosongkan bila isinya diubah selagi perintah berjalan.

## 4. Pembuktian

- Uji di `nexus-core`: aturan target, riwayat, pola berbahaya, pengiriman bersamaan dengan
  target tiruan, baca/tulis snippets di folder sementara.
- Uji `gpui` di `nexus-app`: pintasan, fokus, pengiriman, dialog konfirmasi.
- Tampilan diperiksa pemilik lewat buku besar visual.

