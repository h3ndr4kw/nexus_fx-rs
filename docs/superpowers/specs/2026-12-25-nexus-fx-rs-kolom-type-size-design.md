# File Explorer: kolom Type, dan ukuran folder di kolom Size

Diminta pemilik, 2026-12-25, dengan contoh gambar daftar file Arke: "tambahkan kolom Type", "perhatikan lagi
kolom size". Yang diambil hanya idenya; Arke berlisensi AGPL dan tidak ada kode yang disalin. Keputusan yang
tidak diminta pemilik ditandai *(Keputusan Claude)*.

## 1. Yang terlihat

```
Name ^                        Modified        Type                       Size
Chart                         Nov 15 09:12    Folder                    38 MB
a_lens.exe                    Nov 28 10:00    Application              198 KB
ChartLib.dll                  Nov 15 09:12    Application extension    180 KB
```

- **Urutan** seperti contoh: Name, Modified, Type, Size. Modified dan Type rata kiri, Size rata kanan di tepi.
- **Type**: nama jenis dari Windows, dicari dari ekstensinya saja, jadi berlaku juga untuk file di server.
  Folder ditulis `Folder`. Tanpa ekstensi, termasuk nama seperti `.gitignore`: `File`. Bila Windows hanya
  punya nama internal (`sh_auto_file`), dipakai ekstensinya: `SH File` *(Keputusan Claude)*.
- **Size** memakai ukuran huruf nama file dan warna yang lebih terang dari tanggal, seperti di contoh. Satu
  desimal di bawah 10, selebihnya bulat: `4.1 MB`, `38 MB`, `96 B`.
- **Folder** menampilkan jumlah ukuran isinya, bukan `[DIR]`.
- Klik kepala kolom Type mengurutkan menurut jenis, lalu nama. Folder tetap di atas.
- Panel yang sempit menyembunyikan Type lebih dulu, supaya nama file tetap terbaca *(Keputusan Claude)*.
- Format tanggal tidak diubah; di contoh formatnya lain, tetapi itu tidak diminta.

## 2. Ukuran folder

- Dihitung di latar, paling banyak tiga folder sekaligus, dengan prioritas rendah untuk prosesor dan disk.
  Selama dihitung tertulis `…`.
- Hanya folder yang terlihat. Bila diurutkan menurut Size: semua folder di daftar itu, dan urutannya baru
  disusun setelah semuanya selesai, supaya baris tidak meloncat-loncat *(Keputusan Claude)*.
- Berhenti saat panel pindah ke folder lain.
- Diingat selama aplikasi berjalan. Dihitung ulang (angka lama tetap terlihat) setelah Refresh, setelah
  operasi file di dalamnya, dan saat foldernya dibuka lagi sesudah satu menit *(Keputusan Claude)*.
- Tautan dan junction tidak diikuti. File yang hanya ada di OneDrive dihitung menurut ukuran yang tercatat,
  tanpa mengunduhnya. Yang tidak boleh dibaca tidak ikut dihitung, seperti di Windows Explorer.
- Di server dan di drive jaringan tidak dihitung, tertulis `–`: menelusurinya lewat jaringan terlalu lambat
  *(Keputusan Claude)*.

## 3. Bukan tujuan

Mengatur lebar atau urutan kolom, mematikan hitungan ukuran, jumlah ukuran folder di baris status.
