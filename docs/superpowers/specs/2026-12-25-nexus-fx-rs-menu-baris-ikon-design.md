# NexusFX Rust: Baris ikon dan item Windows di menu klik kanan (rancangan)

Status: **isi diminta pemilik**, 2026-12-25, lewat gambar menu folder Arke dengan dua kotak merah: baris
ikon Cut, Copy, Rename, Delete di atas, dan Show in Windows File Explorer serta Properties (`Alt+Enter`)
di bawah. Butir bertanda *(Keputusan Claude)* belum pernah dibahas dengan pemilik; mohon dicek.

## 1. Maksud dan batas

Menu klik kanan pada **baris** File Explorer mendapat enam item itu. Bukan tujuan: item lain di menu Arke,
submenu, Recycle Bin (Delete tetap permanen dan tetap bertanya dulu), menu area kosong, dan menu halaman
lain. Arke berlisensi AGPL-3.0: hanya gagasannya yang diambil; ikon memakai Material Icons yang sudah ada.

## 2. Susunan menu baris

```
  [ikon]   [ikon]   [ikon]   [ikon]
   Cut      Copy    Rename   Delete
 -----------------------------------
 Open ... Mark                 (tetap)
 -----------------------------------
 Compress, Extract, Compare    (tetap)
 -----------------------------------
 New File ... Refresh          (tetap)
 -----------------------------------
 Show in Windows File Explorer
 Properties                Alt+Enter
```

- Baris ikon **menggantikan** Copy to Clipboard, Rename, dan Delete, supaya tidak ada item ganda
  *(Keputusan Claude)*. Pintasannya tetap, dan muncul di tooltip tombol bersama jumlah itemnya.
- Rename mati bila sasarannya bukan satu. Delete memakai warna galat, seperti baris Delete sebelumnya.
- `..` tidak punya baris ikon maupun item Windows.
- Di server, Show in Windows File Explorer dan Properties tidak ada: Windows tidak mengenal filenya.
- **Papan ketik** *(Keputusan Claude)*: `Bawah` pertama tetap memilih Open, jadi kebiasaan `Bawah`, `Enter`
  tidak berubah. `Atas` dari Open naik ke baris ikon; `Kiri`/`Kanan` berpindah di dalamnya.

## 3. Cut

- `Ctrl+X` atau tombol Cut; `Ctrl+V` lalu **memindahkan**. Tidak bertanya lagi, seperti Windows; nama yang
  sudah ada tetap ditanyakan oleh antrean transfer.
- **File komputer ini:** ditaruh di clipboard Windows bersama `Preferred DropEffect` = pindah, sehingga
  Windows Explorer ikut memindahkan. Sebaliknya, file yang di-cut di Windows Explorer kini dipindahkan
  oleh `Ctrl+V` di sini; sebelumnya disalin *(Keputusan Claude)*.
- **File server** *(Keputusan Claude)*: tidak diunduh. Clipboard memuat path-nya sebagai teks dan sebuah
  tanda; halaman mengingat isinya, dan `Ctrl+V` di panel mana pun memindahkannya. Clipboard yang sudah
  diisi hal lain membuat Cut itu batal, jadi yang ditempel selalu yang terakhir disalin.
- Setelah ditempel, clipboard dikosongkan: Cut berlaku satu kali. Menempel di folder asalnya tidak
  melakukan apa pun, dan Cut-nya tetap berlaku.
- Tidak ada yang berubah pada file sampai ditempel.

## 4. Item Windows

- **Show in Windows File Explorer:** membuka foldernya dengan semua sasaran terpilih
  (`SHOpenFolderAndSelectItems`), di utas sendiri supaya halaman tidak menunggu.
- **Properties:** lembar properti Windows; untuk beberapa sasaran, lembar gabungannya. Dipanggil di utas
  jendela, karena lembar itu membutuhkan antrean pesannya. `Alt+Enter` di daftar file.
- File yang sudah hilang memberi pesan galat di baris status.

## 5. Pendekatan untuk tanda Cut

| | Isi | Rugi |
|---|---|---|
| **A (dipilih)** | Tanda di clipboard itu sendiri, lewat patch clipboard gpui yang sudah ada | Menambah patch pada `vendor/` |
| B | Halaman mengingat path yang di-cut | Salah bila file yang sama lalu disalin di Windows Explorer: `Ctrl+V` akan memindahkannya |

## 6. Uji

Tes untuk susunan menu, papan ketik di menu, Cut dan tempel (lokal, folder asal, clipboard yang berganti),
item yang tidak ada di server, dan pesan galat. Clipboard Windows yang sebenarnya diuji di window station
tersendiri, jadi clipboard pemilik tidak tersentuh. Hasilnya lalu dilihat di aplikasi.
