# NexusFX-rs: Zoom seluruh antarmuka (`ui_zoom`)

Tanggal: 2026-12-12. Acuan Dart: `nexus_fx` `eec7d17` (`lib/widgets/ui_zoom.dart`,
baris `Zoom:` di `lib/screens/settings_screen.dart`, `setUiZoom` di
`lib/services/settings_service.dart`). Branch: `parity-ui-zoom`, dari
`parity-settings-screen` (`ab34170`).

## 1. Tujuan

Baris `Zoom:` di halaman Settings memperbesar atau memperkecil semuanya (terminal, panel,
teks), 50 % sampai 200 %, seperti di Dart. Nilainya `ui_zoom` di `settings.yaml`, yang sudah
dibaca dan ditulis aplikasi Rust tetapi belum dipakai.

Bukan tujuan: shortcut keyboard untuk zoom (Dart tidak punya untuk seluruh UI), zoom per tab
terminal (fitur lain, sudah ada).

## 2. Cara Dart

`UiZoom(zoom, child)` menata isi jendela seolah berukuran `jendela / zoom` dengan
`devicePixelRatio * zoom`, lalu menggambarnya memenuhi jendela. Ukuran jendela di layar tidak
berubah; isinya yang membesar.

## 3. Pendekatan

1. **Menambal crate Windows gpui (dipilih pemilik, 2026-12-12).** gpui mengambil skala dari
   jendela platform dan tidak menyediakan penyetel untuk aplikasi. Salinan
   `gpui-pre-windows` 0.3.10 disimpan di `vendor/` dan diberi satu pengali di atas skala DPI.
   Sama persis dengan mekanisme Dart, semua ikut membesar termasuk komponen pihak ketiga, dan
   kode aplikasi hampir tidak disentuh. Harganya: tambalan dipasang ulang setiap gpui
   dinaikkan versinya.
2. **Mengalikan ukuran satu per satu.** Tanpa tambalan, tetapi sekitar 610 ukuran piksel di
   kode aplikasi harus diubah, dan komponen pihak ketiga tidak ikut merata. Ditolak.
3. **`set_rem_size`.** Aplikasi tidak memakai rem sama sekali. Ditolak.

Uji coba (branch `spike-zoom`, tidak di-merge) membuktikan pendekatan 1: pada `ui_zoom: 1.5`
seluruh isi jendela membesar 1,5 kali.

## 4. Rancangan

### 4.1 Tambalan (`vendor/gpui-pre-windows`, lihat `vendor/README.md`)

- `src/ui_zoom.rs` (baru): nilai zoom se-proses, `set_ui_zoom(f32)`, `ui_zoom()`, dan pesan
  jendela `WM_GPUI_UI_ZOOM_CHANGED` yang dikirim ke jendela gpui milik thread pemanggil.
- `src/window.rs`: skala jendela baru = `DPI / 96 * zoom`.
- `src/events.rs`: hal yang sama saat DPI berubah; penangan pesan baru menghitung ulang
  skala dan menata ulang jendela pada ukuran klien yang sama; ukuran minimum jendela tidak
  ikut zoom (tanpa ini jendela dipaksa membesar pada 200 %).
- Workspace memakainya lewat `[patch.crates-io]`; `vendor` dikecualikan dari workspace.

### 4.2 Aplikasi

- `shell::zoom::apply(zoom)`: satu-satunya tempat aplikasi menyentuh tambalan. Tidak berbuat
  apa-apa di tes (jendela tes bukan jendela platform).
- Saat mulai: dipanggil sebelum jendela dibuat, dengan `ui_zoom` dari settings.
- Saat berjalan: `Root` memanggilnya setiap menggambar dengan nilai settings saat itu; nilai
  yang sama tidak berbuat apa-apa. Jadi perubahan dari halaman Settings berlaku langsung.
- Ukuran jendela (1280 x 780, minimum 800 x 500) tetap dalam piksel logis DPI, tidak ikut
  zoom, seperti Dart.

### 4.3 Baris `Zoom:`

Di Theme & Font, di antara baris ukuran huruf dan Font Weight (12 px di atasnya, 8 px di
bawahnya): label `Zoom:`, "−", nilai dalam persen, "+", tombol teks `Reset`, lalu keterangan
`Everything: terminals, panels, text.` Rentang 0,5 sampai 2,0, langkah 0,1, `Reset` ke 1,0.
Kunci Dart: `settings_zoom_minus`, `settings_zoom_plus`. Simpan lewat antrean tulis halaman
yang sama dengan baris lain.

## 5. Keputusan saya (bukan dari Dart)

1. `Reset` selalu tampil dan aktif, juga pada 100 % (Dart sama).
2. Jendela tidak diubah ukurannya saat zoom berubah; hanya isinya yang ditata ulang.
3. Pada zoom besar di jendela kecil, isi yang tidak muat terpotong seperti di Dart; ukuran
   minimum jendela tidak dinaikkan.
4. `vendor/` berisi salinan utuh paket (sekitar 690 KB) supaya build tidak bergantung pada
   langkah menambal.

## 6. Verifikasi

- Tes: baris Zoom (letak, langkah, batas, Reset, tersimpan ke berkas).
- Di layar (tangkapan jendela aplikasi rilis di folder sementara): 50 %, 100 %, 150 %, 200 %
  saat mulai; perubahan saat berjalan lewat klik pada baris Zoom; klik mengenai sasaran
  setelah di-zoom.
- Tidak diuji: pindah antar-monitor saat di-zoom (DPI sama atau beda), dan perubahan zoom
  saat jendela diminimalkan. Kodenya ada (hasil review), tetapi belum dicoba di layar.
