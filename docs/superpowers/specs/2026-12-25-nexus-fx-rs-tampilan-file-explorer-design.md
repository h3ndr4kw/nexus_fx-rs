# NexusFX Rust: Tampilan baru File Explorer (rancangan)

Status: **rancangan disetujui pemilik**, 2026-12-25 (pilihan A, §3). Acuan rasa: aplikasi Arke
(`Koimsurai/Arke`). Tidak ada di Dart: halaman ini sengaja tidak lagi sama dengan versi Dart, seperti
sidebar sejak memakai gaya herdr. Butir bertanda *(Keputusan Claude)* belum pernah dibahas dengan
pemilik; mohon dicek.

## 1. Maksud

Pemilik ingin File Explorer terasa setenang Arke tanpa mengubah cara kerjanya. Sekarang daftar file
menyatu dengan bingkai jendela, hampir semua bagian bergaris, dan baris yang ditandai atau dipilih
mewarnai teksnya (hijau, biru tebal) sehingga bersaing dengan ikon.

## 2. Tujuan, bukan tujuan, anti-tujuan

Tujuan: panel file menjadi lembaran di atas latar; satu aksen untuk pilihan dan fokus; warna lain datang
dari ikon file; berlaku di ke-20 tema dari warna tema itu sendiri.

Bukan tujuan: sidebar favorit, tampilan grid, pratinjau, bingkai tembus pandang (Mica), tema baru,
animasi, dan perubahan pada menu, dialog, strip tab atau halaman lain. Satu kekecualian: pratinjau di
dialog Appearance, yang harus memperlihatkan baris seperti adanya.

Anti-tujuan (gagal walau "jalan"):
- Kursor dan tanda tidak bisa dibedakan, atau hanya bisa dibedakan dari warnanya.
- Tidak terlihat lagi panel mana yang aktif, atau panel mana yang berada di server.
- Pintasan, klik, seret, ukuran baris atau lebar panel berubah.

Batasan: Arke berlisensi AGPL-3.0. Yang diambil hanya gagasannya; kode, ikon, dan nama Arke tidak
disalin. Ikon tetap Material Icons yang sudah ada.

## 3. Pendekatan

| | Isi | Untung | Rugi |
|---|---|---|---|
| **A (dipilih)** | Tampilan saja; dua panel dan semua pintasan tetap | Kecil; dua panel cocok untuk menyalin antara komputer dan server; B bisa menyusul | Belum ada sidebar, grid, pratinjau |
| B | Tata letak juga | Paling mirip Arke | Fitur baru yang jauh lebih besar; sidebar mengurangi lebar panel |

## 4. Warna, dari tema aktif

- **Lembaran** = yang lebih terang dari `background` dan `surface`; **latar** = yang lebih gelap. Berlaku
  juga di tema terang dan di tema yang `surface`-nya lebih gelap (One Dark Pro, Dark Modern).
- **Sorotan** (pointer): `text` 6%. **Tanda**: `primary` 16% di tema gelap, 12% di tema terang.
- **Kursor**: garis 1 px `primary` penuh. *(Keputusan Claude: Arke memakai 55%, tetapi itu hanya 2,3:1 di
  tema terang, dan di sini kursor adalah alat kerja utama.)*
- **Hijau** (`success`) di panel hanya berarti server: ikon awan di path dan di tombol sumber.
- Dijaga tes di semua tema: teks baris bertanda dan baris yang disorot ≥ 4,5:1; garis kursor dan centang
  ≥ 3:1, di atas lembaran maupun di atas tanda.

## 5. Bagian demi bagian

| Bagian | Menjadi |
|---|---|
| Panel | Lembaran membulat, tepi 1 px, jarak 5 px dari tepi halaman dan antar panel (`PANEL_GAP`). Garis di gagang tengah hilang; batang aksen saat disentuh tetap |
| Panel aktif | Bila dua panel: tepinya `primary` 55%. Bila terminal di salah satu panel memegang keyboard, tepi itu ada di terminal *(Keputusan Claude)* |
| Baris | Tanpa garis bawah. Sorotan, tanda dan kursor membulat, berjarak 1 px dari baris sebelahnya; seluruh tinggi baris tetap bisa diklik. Tinggi 22/28/34 tetap |
| Baris disorot | Latar sorotan; ukuran dan tanggal menguat ke `text` agar tetap terbaca |
| Kursor | Garis aksen; teks berwarna dan setebal biasa |
| Ditandai | Latar tanda, centang aksen di sel kiri, seluruh teks `primary_text`, warna ikon tetap. Kursor di baris bertanda: keduanya terlihat |
| `..` | Nama berwarna seperti folder, tidak lagi biru |
| Tombol header | Tanpa kotak; sorotan saat pointer di atasnya |
| Path | Bidang lembut tanpa tepi; ikon, remah dan pensil tetap |
| Tombol sumber | Tanpa kotak; ikon hijau bila server, selain itu netral |
| Filter | Tepi aksen, bukan hijau *(Keputusan Claude: hijau kini berarti server)* |
| Kepala kolom | Kolom urutan memakai `primary_text` dan panah, bukan biru; garis di bawah kepala tetap |
| Kaki panel, baris status | Tanpa garis; baris status berdiri di atas latar |
| Huruf | Semua teks halaman ini (juga ukuran, tanggal, kolom, status, chip yang diseret) mengikuti Appearance, Font. Pilihan yang tersimpan tidak diubah |
| Terminal di panel | Lembaran yang sama; terminalnya berjarak 4 px dari tepi agar sudutnya tidak menutupi lengkungan |
| Seret ke folder | Sorotan sama seperti kursor di baris bertanda |

### Ditambah 2026-12-26: Up dan New Folder

Diminta pemilik dengan gambar bilah alamat Arke. Keduanya sudah ada di menu dan sebagai pintasan; ini tombolnya,
di header tiap panel: `[Up] [path] [New Folder] [sumber] [panel lain] [CLI] [Refresh]`.

- **Up** membuka folder di atasnya (`Backspace`). Di akar drive atau server: redup dan tidak bisa diklik.
- **New Folder** meminta nama lalu membuat folder di panel itu (`Shift+N`).
- Panel yang tombolnya diklik menjadi panel aktif, seperti Refresh.
- Keduanya hanya ikon; nama dan pintasannya di tooltip. Tulisan `New Folder` seperti di gambar sempat dibuat,
  lalu dihilangkan atas permintaan pemilik. Path selalu punya 84 px.
- Tombol "buka folder ini di panel lain" memakai ikon sinkron, bukan panah, dan tombol sumber hanya menulis huruf
  drive-nya: `C`, bukan `Local Drive (C)`. Daftar pilihan sumber tetap menulis `Local Drive (C)`
  *(Keputusan Claude)*.

## 6. Untuk pembangun

Warna dan ukuran dihitung di satu berkas tanpa gambar (`explorer/look.rs`) agar bisa diuji, seperti
`agents/look.rs`. Perbedaan dari Dart dicatat di README dan di visual ledger.
