# NexusFX Rust: Group sesi (rancangan)

Status: **rancangan**, 2026-12-21. Fitur pemilik sendiri, tidak ada di Dart (`nexus_fx` tidak punya
konsep grup tab). Dibangun di atas Command Pane (`2026-12-20-nexus-fx-rs-command-pane-design.md`)
dan multi-select Quick Connect (`palette/selection.rs`).

## 1. Maksud

Pemilik membuka banyak tab SSH dan sering mengirim perintah ke kumpulan server yang sama
(misalnya semua `kng1-*`). Sekarang kumpulan itu harus dipilih ulang satu per satu di pemilih
node Command Pane. **Group** adalah kumpulan sesi bernama yang disimpan, tampil di sidebar kiri di
bawah `Terminal`, dan bisa dicentang (satu atau beberapa) sebagai target broadcast.

## 2. Tujuan, bukan tujuan, anti-tujuan

Tujuan:
- Membuat, mengubah, menghapus grup; satu sesi boleh di beberapa grup; grup lintas folder.
- Sidebar halaman Terminal menampilkan grup dan tab terbuka anggotanya.
- Memilih grup di sidebar menyaring tab strip ke tab anggotanya; memilih `Terminal` menampilkan
  semua tab (§5.1). **Diputuskan pemilik (2026-12-21, mengganti keputusan "tab strip tetap semua
  tab").**
- Target broadcast mengikuti pilihan di sidebar (§7). **Diputuskan pemilik.**
- Broadcast (dan Runbook dengan target Broadcast) ke gabungan beberapa grup yang dicentang.
- Grup ikut tersinkron bersama sesi lewat folder sesi (OneDrive).

Bukan tujuan (versi ini):
- Layout tab per grup, warna grup di tab, grup bertingkat, urutan grup manual.
- Membuka sesi anggota yang belum terbuka saat broadcast.

Anti-tujuan (gagal walau "jalan"):
- Merusak atau menulis ulang file `.nxsh`, atau membuat aplikasi Dart salah membaca folder sesi.
- Perintah terkirim ke tab yang tidak dimaksud (mis. grup yang sudah tidak dicentang, atau sesi
  yang sudah dikeluarkan dari grup).
- Grup hilang diam-diam karena konflik sinkron OneDrive.

## 3. Pendekatan

| | Tempat simpan | Untung | Rugi |
|---|---|---|---|
| A | `groups.json` di folder data (`.nexus_fx-rs`, samping `snippets.json`) | Paling sederhana, pola sudah ada | Grup tidak ikut ke PC lain, padahal sesi ikut (OneDrive) |
| **B (dipilih)** | Satu file `groups.nxgroups` di folder sesi | Ikut tersinkron bersama sesi yang ID-nya ia simpan; Dart hanya membaca `*.nxsh` (`nxsh_store.dart:105`) dan mengabaikannya | Bisa konflik bila dua PC mengubah hampir bersamaan; perlu baca-ulang-sebelum-simpan |
| C | Nama grup sebagai kolom di tiap `.nxsh` | Tanpa file baru | Grup kosong mustahil, rename menulis banyak file, Dart bisa membuang kolom asing. Dibuang |

**Dipilih pemilik: B**, di folder sesi yang sedang dipakai (`AppPaths::sessions_folder(settings)`;
milik pemilik: OneDrive `Documents\NexusFX\Sessions`).

## 4. Data dan file

### 4.1 Model

- `Group { id, name, sessions: Vec<session_id> }`. `id` tetap (mis. `grp_<mikrodetik>`, cara yang
  sama dengan ID sesi baru); nama boleh diganti tanpa memutus pilihan broadcast.
- Anggota disimpan sebagai **ID sesi**, bukan nama atau path: rename dan pindah folder sesi tidak
  memutus keanggotaan.
- Grup diurutkan menurut nama (tanpa beda huruf besar/kecil). Urutan anggota mengikuti urutan
  daftar sesi.

### 4.2 File `groups.nxgroups`

- Lokasi: akar folder sesi yang sedang dipakai. Pindah folder sesi di Settings hanya mengganti
  path (`settings/page.rs`), jadi grup ikut folder dengan sendirinya: folder baru tanpa file berarti
  tanpa grup. Tidak ada migrasi.
- Isi JSON, indentasi dua spasi:

```json
{
  "format": "nxgroups",
  "version": 1,
  "groups": [
    { "id": "grp_1766300000000000", "name": "kng1-app", "color": "cyan", "sessions": ["sess_…", "sess_…"] }
  ]
}
```

- `color` *(diminta pemilik 2026-12-25)*: warna kotak grup di sidebar, satu dari `cyan`, `yellow`, `blue`,
  `magenta`, `green`, `red`. Aturannya dari herdr: grup baru mendapat warna yang paling jarang dipakai, lalu
  warna itu tetap miliknya. Grup tanpa warna mendapatkannya saat dibaca, dan baru ditulis pada perubahan grup
  berikutnya. Nilai lain dibiarkan di file.
- Kunci yang tidak dikenal (di akar dan di tiap grup) disimpan apa adanya saat menulis ulang,
  seperti `extra` pada `.nxsh`.
- Menulis: ke file sementara di folder yang sama lalu rename, seperti penyimpanan `.nxsh`.
- File tidak ada = nol grup, bukan galat. File tidak terbaca / JSON rusak / `format` lain: grup
  dianggap kosong **dan file tidak ditimpa**; sidebar menampilkan satu baris peringatan
  (`groups.nxgroups cannot be read: …`). Membuat grup baru saat itu ditolak dengan pesan yang sama.
- Store sesi Rust hanya menghapus file sesinya sendiri dan folder kosong; file ini tidak tersentuh.
  Dart pun hanya membaca `*.nxsh`. Tes perlu memastikan keduanya untuk sisi Rust.
- *(Keputusan Claude.)* Selama sesi masih disimpan di `sessions.json` lama (`pending_migration`,
  belum pindah ke folder `.nxsh`), fitur grup **mati**: tidak ada file yang dibaca/ditulis, sidebar
  menampilkan satu baris `Groups are available once sessions are kept as files.` dan menu
  `Add to group` tidak muncul.

### 4.3 Sinkron dan konflik

- *(Keputusan Claude.)* Perubahan disimpan sebagai **operasi**, bukan potret seluruh grup:
  `create`, `rename`, `add members`, `remove members`, `delete`. Tiap simpan: baca ulang file,
  terapkan operasi ke isi terbaru, tulis. Perubahan PC lain pada anggota lain tidak tertimpa.
  - Dialog Edit hanya menghasilkan operasi dari yang diubah di dialog itu (anggota yang ditambah,
    anggota yang dilepas, nama baru), dihitung terhadap isi saat dialog dibuka.
  - Operasi ke grup yang sudah tidak ada (dihapus di PC lain) dibatalkan; grup **tidak hidup lagi**.
    Pesan: `The group "<nama>" was deleted elsewhere.`
  - `rename`/`create` yang bertabrakan nama dengan isi terbaru ditolak dengan pesan nama kembar.
- Baca ulang juga saat dialog Sessions dibuka (sama dengan sesi, `sessions/dialog.rs:326`), saat
  dialog grup dibuka, dan saat pemilih node Command Pane dibuka. Tidak ada pemantau folder.
- Salinan konflik OneDrive (`groups-<nama PC>.nxgroups` dan sejenisnya, yaitu file
  `groups*.nxgroups` selain milik kita) dideteksi saat membaca; sidebar menampilkan peringatan dengan
  nama filenya. Tidak digabung otomatis.

### 4.4 Sesi yang hilang

- *(Keputusan Claude.)* ID sesi yang tidak ada di daftar sesi **diabaikan saat dipakai** (tidak
  tampil, tidak dihitung, tidak dikirimi) dan **tidak pernah dibuang otomatis**: sesi bisa
  sementara tidak terlihat (OneDrive belum selesai menyinkronkan, atau store sesi gagal dibaca dan
  hanya berisi LOCAL). Karena simpan berupa operasi (§4.3), ID itu tetap di file.
- ID keluar dari grup hanya lewat tindakan eksplisit: `Remove from group`, Edit sessions, atau
  menghapus sesi lewat Session Manager (operasi `remove members` dari semua grup).
- Saat store sesi punya galat baca (`load_error`), grup tidak disimpan sama sekali (menu dan
  dialog grup mati), agar tidak ada keputusan yang diambil dari daftar sesi yang tidak lengkap.

### 4.5 Letak kode

- `nexus-core/src/groups.rs`: model, baca/tulis, gabung saat simpan, aturan nama, menerjemahkan
  grup ke tab terbuka. Diakses lewat `Workspace` seperti sesi.
- `nexus-core/src/paths.rs`: `groups_file(settings)` = folder sesi + `groups.nxgroups`.

## 5. Sidebar (halaman Terminal)

- Di bawah item `Terminal` di sidebar kiri (`shell/sidebar.rs`), **hanya saat halaman Terminal
  aktif**. Halaman File Explorer tidak menampilkannya.

```
Terminal                 +
  ■ kng1-app        3
      kng1-app01
      kng1-app02
      kng1-app02 #2
  ■ prod-db         0
  ■ Other           2
      LOCAL
      web-01
File Explorer
```

- Tiap grup: kotak berwarna seperti di herdr (§4.2; klik = buka/tutup; pengganti segitiga, diminta pemilik
  2026-12-25; `Other` abu-abu), nama, dan `terbuka/total`: anggota yang punya tab dari anggota
  yang dikenal PC ini (dua tab satu sesi dihitung sekali). **Diminta pemilik (2026-12-21): grup yang
  belum dibuka tidak boleh terlihat kosong.** Sebelumnya: jumlah tab terbuka anggotanya. Status buka/tutup diingat
  selama aplikasi berjalan (tidak disimpan).
- Di bawah grup: tab terbuka dari sesi anggota, dengan judul tab seperti di tab strip, urut seperti
  tab strip (kiri lalu kanan). Tab yang masuk dua grup tampil di keduanya.
- Lalu anggota yang belum punya tab, redup, urut daftar sesi. Klik: memilih grup itu dan membuka
  sesinya sebagai tab. Tab terbuka diberi titik status sambungan.
- `Other` (sampai 2026-12-25 `Lainnya`; diganti atas permintaan pemilik): tab terbuka yang tidak masuk grup mana pun. Tidak tampil bila kosong.
- Klik tab di sidebar: pindah ke tab itu (pane-nya ikut aktif).
- **Judul `Sessions` di atas grup adalah teks biasa, bukan tombol (diputuskan pemilik, 2026-12-25)**: abu-abu redup, tidak bisa diklik atau tersorot. Hanya `+` di ujung kanannya yang tombol, berwarna sama, sejajar dengan jumlah tab grup: dialog `New Session Group`; klik kanan: `New group…` dan
  `Save open tabs as group…`. `Create` membuka sesi terpilih yang belum punya tab (lebih dari
  sepuluh ditanya dulu). *(Diminta pemilik saat mencoba tahap B.)*
- Klik segitiga: buka/tutup daftarnya. Klik nama grup: memilih grup itu (§5.1). **Klik ganda** grup: buka semua sesi anggota yang belum
  terbuka sebagai tab di panel kiri; lebih dari sepuluh ditanya dulu (`open_many_prompt`, seperti
  Quick Connect). Grup tanpa tab terbuka juga bisa dibuka lewat menu `Open all`.
- Daftar panjang menggulung di dalam sidebar. **Disetujui pemilik (2026-12-25):**
  - Scroll bar tipis (4 px) di tepi kanan, tampil selama kursor di atas daftar dan sesaat setelah
    daftar bergerak; bisa ditarik. Panel Agents dan daftar `Ctrl+Space` memakai yang sama
    (`widgets/scroll_list.rs`).
  - Daftar bergeser ke baris yang tersorot saat sorotannya pindah, dan menjaganya tetap terlihat saat
    daftar memendek (panel Agents muncul). Selain itu tidak: pemilik bebas menggulir menjauh.
  - Kaca pembesar di kiri `+` membuka kotak pencarian di bawah judul. Yang tersisa: grup yang namanya
    cocok (utuh), dan dari grup lain serta `Other` hanya sesi yang nama atau host-nya cocok. Grup yang
    dilipat tetap memperlihatkan hasilnya. `Esc` atau kaca pembesar menutupnya dan mengembalikan
    keyboard ke terminal. *(Keputusan Claude.)* Kata `Other` sendiri tidak dicari, dan sesi tanpa grup
    yang belum terbuka memang tidak ada di sidebar: pesan kosongnya menunjuk ke `Ctrl+Space`.
  - `Ctrl+Space`, `+` di tab strip, dan `Ctrl+Shift+P` menampilkan nama grup di belakang host sesi,
    dan mencarinya juga.

### 5.1 Grup terpilih dan tab strip

- Yang terpilih satu dari: `Terminal` (awal, semua tab; tanpa baris di sidebar sejak 2026-12-25), satu grup, atau `Other`. Barisnya tersorot seperti
  item sidebar terpilih. Pilihan diingat selama aplikasi berjalan (tidak disimpan).
- **Yang tersorot hanya baris yang terakhir dipilih (diputuskan pemilik, 2026-12-22 dan 2026-12-24).**
  Memilih atau membuka sebuah tab (di sidebar, tab strip, atau dengan pintasan) memindahkan sorotan
  dari baris grup ke tab itu; mengklik nama grup mengembalikannya. Tab strip dan target broadcast
  tetap mengikuti grupnya. *(Keputusan Claude.)* Grup yang dilipat tersorot mewakili tabnya yang tidak
  terlihat, dan selama semua tab tampil hanya tab itu yang tersorot.
- Tab strip (panel kiri dan kanan saat split) hanya menampilkan tab yang lolos pilihan: `Terminal`
  semua tab, grup tab anggotanya, `Other` tab tanpa grup. Urutan, judul, dan tombolnya tidak
  berubah; tab yang tersembunyi tetap tersambung dan tetap tampil di bawah grupnya di sidebar.
- Memilih: klik `Terminal` di title bar saat halamannya sudah tampil *(keputusan Claude; `Alt+2` tidak, karena target broadcast ikut berubah)*, klik nama grup atau `Other`, atau klik tab di bawah grup di
  sidebar *(keputusan Claude: memilih grup tempat baris itu, lalu pindah ke tabnya)*.
- Bila tab aktif sebuah panel tersembunyi, tab pertama yang tampil di panel itu menjadi aktif.
- Grup terpilih tanpa tab terbuka: tab strip kosong dengan tulisan
  `No open tabs in <grup>. Double-click the group to open its sessions.`
- *(Keputusan Claude.)* Membuka tab yang tidak lolos pilihan (Session Manager, Quick Connect, menu)
  mengembalikan pilihan ke `Terminal`, supaya tab baru tidak pernah tersembunyi. Membuka anggota
  grup terpilih (klik ganda, `Open all`, `Create`) tidak mengubah pilihan.
- Grup terpilih dihapus (di sini atau di PC lain) atau file grup tidak terbaca: pilihan kembali ke
  `Terminal`.
- Pintasan pindah tab (Ctrl+Tab, Ctrl+1..9) hanya melewati tab yang tampil.
- Mode sidebar ringkas (`compact`): grup tidak ditampilkan.

## 6. Membuat dan mengubah grup

### 6.1 Dialog grup

Satu dialog untuk `New Session Group` (nama judulnya dari pemilik, 2026-12-25) dan `Edit Group`:

```
┌ New Session Group ───────────────────────┐
│ Name   [ kng1-app                      ] │
│ Search [ kng1                          ] │
│ ☑ kng1-app01   prod / Connect SSH to …   │
│ ☑ kng1-app02   prod / Connect SSH to …   │
│ ☐ kng1-db01    db   / Connect SSH to …   │
│                          2 selected      │
│                      [Cancel]  [Create]  │
└──────────────────────────────────────────┘
```

- Daftar: semua sesi dari semua folder, datar, urut nama; subtitle = path folder + teks sesi seperti
  Quick Connect.
- Memilih: klik/`Space` pada kotak centang, serta tombol multi-select Quick Connect (`Shift+↑/↓`,
  `Ctrl+↑/↓`, `Ctrl+Space`, `Ctrl+klik`) dan `Ctrl+A` = centang semua hasil pencarian. **Beda
  dengan Quick Connect: mengetik pencarian tidak melepas centang.** Memakai ulang
  `palette/selection.rs` sebisanya, tetapi pilihan disimpan sebagai ID sesi (bukan baris) agar
  bertahan lintas pencarian.
- `Create`/`Save` mati bila nama kosong atau kembar. Grup tanpa anggota boleh dibuat.
- Nama: dipangkas; tidak boleh kosong; tidak boleh sama dengan grup lain tanpa beda huruf besar/kecil.
  Pesan di bawah kolom nama: `A group with this name already exists.`

### 6.2 Jalan masuk

| Dari | Apa |
|---|---|
| Sidebar `+` | Dialog kosong |
| Sidebar, menu sidebar | `Save open tabs as group…`: dialog dengan sesi semua tab terbuka sudah tercentang |
| Menu klik kanan tab (tab strip) | `Add to group ▸` daftar grup (yang sudah memuat sesi itu bercentang, klik = tambah/keluarkan) + `New group…` (dialog dengan sesi itu tercentang) |
| Session Manager, menu klik kanan sesi (juga multi-pilihan) | `Add to group ▸` sama seperti di atas, berlaku untuk semua sesi terpilih; `New group…` |
| Sidebar, klik kanan grup | `Open all`, `Rename`, `Edit`, `Delete` *(label diminta pemilik, 2026-12-25)* |
| Sidebar, klik kanan `Other` | Menu yang sama dengan grup *(diputuskan pemilik, 2026-12-24)*. *(Keputusan Claude.)* `Rename` dan `Edit`: dialog `New Session Group` dengan sesi tabnya sudah tercentang; `Delete`: menutup tab-tabnya setelah bertanya, sesinya tidak dihapus; `Open all` selalu mati |
| Sidebar, klik kanan tab di bawah grup | `Remove from group` (mengeluarkan sesinya dari grup itu, tab tetap terbuka) |

- `Delete` meminta konfirmasi (`Delete group "<nama>"? Its sessions are not deleted.`).

## 7. Broadcast ke grup

- **Target mengikuti pilihan sidebar (diputuskan pemilik):** memilih grup membuat target `Groups`
  dengan grup itu; memilih `Terminal` membuat target `All`; *(keputusan Claude)* memilih `Other`
  membuat target pilihan sendiri berisi tab `Other` saat itu. Mengubah target di pemilih node
  sesudahnya tidak mengubah pilihan sidebar; memilih lagi di sidebar menimpa target. Dengan begitu
  yang tampil di layar sama dengan yang dikirimi, kecuali pemakai sengaja mengubahnya.
- `Broadcast all` = `All nodes` di pemilih node: semua tab, termasuk yang tersembunyi filter.

- Pemilih node Command Pane mendapat bagian **Groups** di atas daftar node: satu baris bercentang
  per grup, dengan jumlah tab terbukanya. **Diputuskan pemilik: bisa mencentang beberapa grup.**
- `broadcast::Selection` mendapat target `Groups` dengan himpunan **ID grup**. Targetnya = tab
  terbuka yang sesinya anggota salah satu grup tercentang, urut tab strip, **tanpa ganda**.
- Grup dan target lain saling meniadakan, sebagai satu pilihan:
  - Mencentang grup saat target `All`/`Left`/`Right`/pilihan sendiri: target menjadi `Groups`
    dengan grup itu saja.
  - Menekan satu baris node saat target `Groups`: menjadi pilihan sendiri, berangkat dari tab yang
    tadi dituju grup (seperti `toggle` dari preset sekarang).
  - `All nodes` / `None` berlaku seperti sekarang dan mengosongkan centang grup.
  - *(Keputusan Claude.)* Melepas centang grup terakhir: menjadi `None` (tidak ada target, tombol
    Run mati), **bukan** `All`.
- Target `Groups` mengikuti anggota secara langsung: tab anggota yang baru dibuka ikut; sesi yang
  dikeluarkan dari grup langsung tidak dikirimi.
- Berlaku pada kedua panel tanpa melihat split (seperti pilihan sendiri).
- *(Keputusan Claude.)* Target `Groups` **tidak pernah otomatis menjadi `All`**, berbeda dengan
  pilihan sendiri yang kosong (`Selection::prune`, `broadcast.rs`). Bila grup tercentang tidak
  punya tab terbuka, semua anggotanya ditutup, grupnya dihapus di PC lain, atau file grup tidak
  terbaca, target tetap `Groups`; mengirim menampilkan pesan di bawah. Grup yang sudah tidak ada
  dibuang dari centang; bila tidak tersisa satu pun, target menjadi `None`.
- Grup dengan nol tab terbuka tetap bisa dicentang.
- Hanya sesi tersambung yang dikirimi, seperti sekarang. Bila tidak ada:
  `No connected SSH sessions in the selected groups to send command.`
- Label target di pane: `group kng1-app` atau `3 groups`.
- Runbook dengan target Broadcast (`Synced with Command Pane`) otomatis memakai target yang sama.

## 8. Tahapan

Tiap tahap bisa dipakai dan di-merge sendiri.

| Tahap | Isi |
|---|---|
| A | `groups.rs` + file `groups.nxgroups` + aturan (tanpa UI), tes di core |
| B | Sidebar grup, dialog grup, menu tab, menu Session Manager |
| C | Grup terpilih + filter tab strip (§5.1); broadcast ke grup (pemilih node, `Selection`, label, pesan), target ikut pilihan sidebar, Runbook (Nexus Notebook) ikut |

## 9. Uji

- Core: baca/tulis, operasi diterapkan ke isi terbaru (dua "PC" mengubah anggota berbeda: keduanya
  bertahan; grup dihapus di satu sisi tidak hidup lagi), kunci asing bertahan, file rusak tidak
  ditimpa, sesi hilang diabaikan dan **tetap di file**, tidak menyimpan saat `load_error`, mode
  `sessions.json` lama mematikan grup, `Groups` tidak pernah otomatis menjadi `All`,
  deteksi salinan konflik, aturan nama, terjemahan grup → tab (gabungan,
  tanpa ganda, urutan), `Selection` untuk semua aturan di §7; store sesi tidak menyentuh
  `groups.nxgroups`.
- App (gpui): sidebar menampilkan grup/`Other` dan klik pindah tab; klik ganda membuka anggota
  (dan bertanya di atas sepuluh); dialog: pencarian tidak melepas centang, nama kembar ditolak;
  menu `Add to group`; pemilih node mencentang dua grup lalu mengirim ke gabungannya; memilih
  grup menyaring tab strip kedua panel dan mengubah target broadcast, `Terminal` mengembalikan
  semua tab dan `All`; tab aktif yang tersembunyi berpindah; membuka tab luar grup kembali ke
  `Terminal`.
- Semua tes memakai folder sementara (`AppPaths::with_roots`), **tidak pernah** folder data atau
  folder sesi asli.

## 10. Diserahkan ke pembangun

- Tata letak dan gaya visual sidebar, dialog, dan bagian Groups di pemilih node, mengikuti tema dan
  komponen yang ada.
- Ikon, teks tooltip, pintasan papan ketik (bila ada) untuk `New Session Group`.
- Perilaku gulir dan fokus papan ketik di sidebar grup.
- README: bagian fitur di luar Dart, dan baris di tabel pintasan bila ada.
