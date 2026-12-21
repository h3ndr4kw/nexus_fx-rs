# Sessions dialog: memilih banyak session dari kotak search

Tanggal: 2026-12-21. Status: disetujui owner.

## Maksud

Owner mengetik misalnya `kng` di kotak search dialog Sessions, memilih
beberapa node hasilnya, lalu menekan Enter untuk membuka semuanya, tanpa
mouse. Hari ini search sudah mencari di semua folder dan multi-select sudah
ada (Ctrl/Shift+klik, Shift+panah dan Ctrl+A di daftar). Hanya saja, selama
fokus di kotak search, yang jalan cuma ↑/↓, Enter dan Esc. Dart juga begitu
(`sessions_screen.dart` `_handleKeyEvent`), jadi ini fitur baru di luar
parity.

## Yang dibangun

Selama fokus di kotak search:

- **Shift+↑ / Shift+↓**: memperluas atau mempersempit pilihan, sama seperti
  Shift+panah di daftar (`extend_by`), dan berhenti di baris yang bukan
  session.
- **Ctrl+↑ / Ctrl+↓** (tambahan saat implementasi): memindah kursor tanpa
  menghapus pilihan, seperti di Windows Explorer. Tanpa ini Ctrl+Space hanya
  bisa melepas, karena panah biasa selalu kembali ke satu session. Baris
  kursor yang tidak terpilih diberi outline.
- **Ctrl+Space**: menambah atau melepas session di bawah kursor dari pilihan
  (seperti Ctrl+klik); kursor tetap di tempat. Pada folder tidak berbuat
  apa-apa.
- **Ctrl+Enter**: membuka semua session hasil search, urut sesuai daftar.
  Lebih dari 10 tetap ditanya dulu (`open_many_prompt`). Tanpa query,
  artinya semua session yang tampil di folder ini.
- **Enter**: membuka pilihan (satu atau banyak), di mana pun kursornya.
  Bila semua pilihan dilepas, Enter tidak membuka apa-apa.
- Tombol yang sama juga jalan saat fokus di daftar. Delete mengikuti
  pilihan, bukan baris kursor. Mengetik di search, klik biasa, atau panah
  biasa kembali ke satu session.
- Tombol-tombol ini dimakan dialog, jadi tidak sampai ke kotak teks.
  Ctrl+A tetap milik kotak teks (memilih teksnya).

Footer menampilkan `N selected` di kiri tombol Connect bila pilihan lebih
dari satu.

## Bukan tujuan

- Pencocokan search tetap *mengandung* (nama, host, user, deskripsi), bukan
  *diawali*.

## Pendekatan

Satu-satunya yang masuk akal: tambahkan tombol di cabang `search_focused`
dari `SessionList::key` dan perbarui daftar tombol yang dimakan di
`SessionsDialog::on_key`. Alternatif memakai Ctrl+A untuk memilih semua
hasil ditolak karena merebut select-all teks; Space untuk toggle ditolak
karena Space diketik ke query.

## Dibiarkan ke builder

Teks dan gaya label `N selected` (12 px, warna muted, sama dengan teks
footer lain). Baris shortcut di halaman Keyboard Shortcuts bila ada daftar
untuk dialog Sessions.
