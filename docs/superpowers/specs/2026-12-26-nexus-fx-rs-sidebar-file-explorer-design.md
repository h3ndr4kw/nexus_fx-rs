# File Explorer: sidebar tempat dan disk (rancangan)

Status: **disetujui pemilik**, 2026-12-26, dari gambar File Explorer Arke. Yang diambil hanya idenya; Arke
berlisensi AGPL dan tidak ada kode atau ikon yang disalin. Butir bertanda *(Keputusan Claude)* belum pernah
dibahas dengan pemilik; mohon dicek. Ini bagian sidebar dari pilihan B di rancangan tampilan 2026-12-25.

## 1. Maksud

Pindah folder dan memantau sisa disk langsung dari File Explorer, tanpa membuka Windows Explorer.

## 2. Kapan terlihat

Hanya bila tab memakai **satu panel** dan panel itu membuka **komputer ini**. Dua panel, atau panel di server:
tidak ada sidebar. Tab baru tetap dibuka dua panel, jadi sidebar muncul setelah `Ctrl+D`.

## 3. Yang terlihat

```
 Home
 Favorites
  Desktop    Downloads  Documents
  Pictures   Music      Videos
  Development
 This PC
  OneDrive
  C (C:)                    12 GB
  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━──
  D (D:)                   157 GB
  ━━━━━━━━━━━━━━────────────────
```

- **Home** membuka folder pengguna. Karena itu baris nama pengguna di This PC pada gambar tidak diulang.
- **Favorites**: enam folder standar Windows (yang ada saja), lalu folder yang disematkan. Klik kanan sebuah
  folder di daftar file: `Pin to Sidebar`, atau `Unpin from Sidebar`. Klik kanan sematan di sidebar: `Open`,
  `Unpin from Sidebar`. Sematan disimpan di `settings.yaml`.
- **This PC**: folder OneDrive, lalu tiap drive. Namanya label drive dan hurufnya; tanpa label dipakai jenisnya
  (`Local disk (C:)`). Di kanan: sisa ruang. Garis: bagian yang terpakai, jingga, dan merah mulai 90%.
- **Klik** membuka folder itu di panel. **Sorotan** ada pada tempat yang sedang dibuka; bila folder itu bukan
  salah satu tempat, pada drive-nya.
- **Lebar** digeser, 200 sampai 350 px, awalnya 230, dan disimpan. Klik dua kali di gagangnya: kembali 230.
- Tanpa isian dan tanpa tepi, seperti sidebar halaman Terminal. Ukuran huruf dan baris mengikuti Appearance.
- Letaknya di bawah strip tab, bukan di sampingnya seperti di gambar: strip tab tidak boleh bergeser saat
  pindah antara tab satu panel dan dua panel *(Keputusan Claude)*.

## 4. Pemakaian disk

- Dibaca di latar, tiap drive sendiri-sendiri. Drive jaringan yang mati tidak menahan halaman maupun drive lain,
  dan tidak ditanya lagi selama jawabannya belum datang.
- Dibaca ulang paling sering tiap 10 detik selama sidebar terlihat, dan saat Refresh *(Keputusan Claude)*.
- Drive tanpa media, dan drive CD/DVD, tanpa angka dan garis; CD/DVD tidak dibaca supaya tidak terus berputar
  *(Keputusan Claude)*.

## 5. `Ctrl+D`

Satu panel selalu menampilkan panel yang aktif. Sebelumnya selalu panel kiri, padahal tombol keyboard bekerja di
panel aktif: dengan panel kanan aktif, `d` mengenai folder yang tidak terlihat. `Tab`, `Ctrl+H` dan `Ctrl+L` di
satu panel menukar panel yang terlihat *(Keputusan Claude)*.

## 6. Pendekatan

| | Isi | Untung | Rugi |
|---|---|---|---|
| **A (dipilih)** | Sidebar saja | Menjawab yang diminta; daftar file tidak berubah | Paste, menu urutan dan grid belum ada |
| B | Seluruh gambar | Paling mirip | Tampilan grid dan kolom adalah pekerjaan besar tersendiri |

## 7. Bukan tujuan

Bagian Network, panah untuk membuka subfolder di sidebar, ikon di baris bawah gambar, tombol Paste, menu urutan,
tampilan grid, menyeret file ke sidebar, mengurutkan sematan, sidebar pada dua panel atau di server. Di Linux
tidak ada drive, jadi This PC tidak tampil.
