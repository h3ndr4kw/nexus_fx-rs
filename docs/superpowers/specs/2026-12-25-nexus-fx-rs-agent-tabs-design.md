# NexusFX Rust: Tab agent dan panel Agents (rancangan)

Status: **rancangan disetujui pemilik**, 2026-12-25; belum dibangun. Fitur pemilik sendiri, tidak ada
di Dart. Acuan perilaku: aplikasi herdr (`herdrdev/herdr`, Apache-2.0, commit `fc0f99a5`).
Butir bertanda *(Keputusan Claude)* belum pernah dibahas dengan pemilik; mohon dicek.

## 1. Maksud

Pemilik menjalankan agent coding (Claude Code, Antigravity CLI `agy`) di beberapa tab. Sekarang semua
tab terlihat sama, jadi harus dibuka satu per satu untuk tahu agent mana yang bekerja, selesai, atau
menunggu jawaban. Tab dan panel kiri bawah harus menjawab itu sekilas.

## 2. Tujuan, bukan tujuan, anti-tujuan

Tujuan:
- Nama dan ikon tab berubah selama agent berjalan, lingkaran berputar selama agent bekerja, dan semuanya
  kembali seperti semula saat agent keluar.
- Panel `Agents` di bawah sidebar halaman Terminal: semua agent di semua tab, yang menunggu di atas.
- Tab lokal didukung penuh. Tab SSH: hanya Claude Code dan OpenCode yang judul terminalnya sampai ke
  NexusFX. (OpenCode ditambahkan 2026-12-25 atas permintaan pemilik, setelah rancangan disetujui.)
- Agent lain mudah ditambah: satu varian, satu baris nama proses, satu tabel aturan.
- Suara saat agent selesai dan saat agent butuh jawaban (§6.5). (Ditambahkan 2026-12-25 atas permintaan
  pemilik; semula bukan tujuan.)

Bukan tujuan: notifikasi, riwayat agent, status agent di File Explorer, memasang hook di
Claude Code, dan mengenali `agy` lewat SSH.

Anti-tujuan (gagal walau "jalan"):
- Perintah broadcast atau runbook salah sasaran karena nama tab berubah (§6.2).
- Status dari teks lama: layar yang sedang digulir pemilik tidak boleh mengubah status.
- Program lain disangka agent, atau tab tetap bernama agent setelah agent keluar.
- Aplikasi terus bekerja saat tidak ada keluaran baru.

## 3. Pendekatan

| | Cara mengenali | Untung | Rugi |
|---|---|---|---|
| **A (dipilih)** | Proses di bawah shell, lalu judul terminal dan teks layar, seperti herdr | Tanpa mengubah konfigurasi agent; berlaku untuk `agy`; aturan sudah teruji di herdr | Aturan teks bisa usang saat tampilan agent berubah |
| B | Judul terminal saja | Paling sederhana, berlaku lewat SSH | `agy` tidak punya aturan judul; judul lama tertinggal setelah agent keluar |
| C | Hook Claude Code yang melapor ke NexusFX | Status paling pasti | Mengubah konfigurasi di tiap mesin; tidak menolong `agy` |

A adalah rancangan yang disetujui pemilik; untuk SSH ia menyusut menjadi B khusus Claude. B dan C
dipertimbangkan saat menulis dokumen ini, tidak ditawarkan terpisah.

## 4. Mengenali agent

### 4.1 Tab lokal: dari proses

- Koneksi lokal mencatat PID shell-nya. Pohon proses di bawah PID itu ditelusuri dari yang terdekat;
  agent pertama yang ditemukan menang (agent yang dijalankan agent lain tidak dihitung).
- Nama proses (tanpa `.exe`, tanpa beda huruf besar/kecil): `claude` = Claude Code; `agy` dan
  `antigravity-cli` = Antigravity; `opencode` = OpenCode. `node` dan `bun` = Claude Code bila salah satu argumennya memuat
  `@anthropic-ai/claude-code/` (pemasangan lewat npm).
- `antigravity` **tidak** dihitung, berbeda dari herdr: di PC pemilik `Antigravity.exe` adalah IDE,
  dan bisa dibuka dari shell. Proses di bawah editor (`antigravity`, `antigravity ide`, `code`,
  `cursor`) juga tidak ditelusuri: agent di dalamnya bukan milik tab.
- Argumen sebuah proses dibaca sekali saja, dan semua yang belum diketahui dibaca bersamaan: di Windows
  setiap pembacaan menelusuri seluruh proses komputer.
- Anak yang mulai lebih dulu dari induknya diabaikan (Windows memakai ulang PID).
- Agent yang berjalan di dalam `ssh` yang diketik di tab lokal tidak dikenali.

### 4.2 Tab SSH: dari judul

- Claude dikenali saat judul diawali `✳ `. Setelah dikenali, judul berawalan simbol berputar juga
  miliknya. Judul lain, atau judul kosong, berarti Claude sudah keluar.
- OpenCode dikenali saat judul persis `OpenCode` (layar awal, atau sesi yang belum punya nama) atau
  diawali `OC | `. Saat keluar ia mengosongkan judulnya.
- Simbol berputar saja tidak cukup untuk mengenali Claude: Codex memakai simbol yang sama. Akibatnya
  `claude "tugas"` baru dikenali saat pertama kali idle.
- Batas yang diketahui: tmux hanya meneruskan judul dengan `set-titles on` dan `set-titles-string '#T'`; dan bila shell di server
  tidak pernah mengganti judul, tab bisa tetap bernama Claude setelah Claude keluar.

### 4.3 Kapan diperiksa

- Tiap 500 ms, tetapi hanya sesi tersambung yang punya keluaran baru sejak pemeriksaan terakhir. Tab
  lokal yang sedang punya agent juga diperiksa ulang tiap 5 detik. Tanpa keluaran, tidak ada kerja.
- Daftar proses diambil sekali per putaran untuk semua tab lokal.
- Tab tersembunyi ikut diperiksa. Terminal File Explorer tidak.
- Koneksi yang putus langsung menghapus agent dari tab itu.

## 5. Status

Tiga status: **Waiting** (butuh jawaban), **Working**, **Idle**. Dibaca dari judul dan layar *hidup*
(baris terbawah buffer), bukan dari bagian yang sedang digulir. Aturan diperiksa berurutan; yang
pertama cocok menang. "Memuat" tidak membedakan huruf besar/kecil. Diringkas dari
`distribution/agent-detection/{claude,antigravity,opencode}.toml` herdr. Di tabel, `\|` dibaca `|`.

"Garis" = baris yang diawali `─` dan seluruhnya `─`, atau diawali sedikitnya tiga `─` (garis bernama
seperti `─── Release build ─` termasuk). "Kotak prompt" = baris di antara dua garis terbawah. "Pertanyaan" = semua di bawah garis
terakhir; bila di bawahnya kosong, baris di antara dua garis terbawah, sebab sesi yang diberi nama
menggambar garis bernama di bawah pertanyaannya.

C3b ditambahkan setelah tinjauan akhir. Claude bertanya dengan banyak kalimat (membuat file, mengedit,
mengambil halaman web, menyetujui rencana), dan C7 hanya mengenal satu. Contoh layarnya direkam dari
Claude Code 2.1.358.

### 5.1 Claude Code

| # | Status | Di mana | Syarat |
|---|---|---|---|
| C1 | Working | judul | `^[\x{2800}-\x{28FF}\x{25D0}-\x{25D3}] ` |
| C2 | tidak berubah | 3 baris isi terakhir | memuat `showing detailed transcript` |
| C3 | Waiting | pertanyaan | memuat `esc to cancel`, dan (`enter to confirm`, atau `enter to select` dengan `to navigate`) |
| C3b | Waiting | pertanyaan | satu baris cocok `^\s*❯\s*\d+\.\s` (jawaban bernomor yang sedang dipilih), dan memuat salah satu dari `esc to cancel`, `do you want to`, `would you like to` |
| C4 | Working | 12 baris isi terakhir | satu baris cocok `^\s*[⏸⏵].*esc to interrupt(?:\s\|·\|$)`, atau `^\s*[*·✢✳✶✻✽]\s+\S.*…(?:\s+\(\d+[smh](?:\s\|·)\|\s*$)`, atau `^\s*[*·✢✶✻✽]\s+Waiting for [1-9]\d* background agents? to finish\s*$` |
| C5 | Idle | kotak prompt | satu baris cocok `^\s*❯`, dan tidak memuat `esc to cancel`, `enter to select`, `to navigate` |
| C6 | Waiting | 15 baris isi terakhir | satu baris cocok `(?i)^\s*enter to (?:confirm\|select)\b.*esc to cancel\s*$` |
| C7 | Waiting | seluruh layar | memuat `do you want to proceed?`; satu baris cocok `(?i)^\s*❯?\s*(?:1\.\s*)?yes\b`; dan memuat salah satu dari `esc to cancel`, `tab to amend`, `ctrl+e to explain` |
| C8 | Idle | judul | `^✳(?: \|$)` |

### 5.2 Antigravity

| # | Status | Di mana | Syarat |
|---|---|---|---|
| A1 | Waiting | 2 baris isi terakhir | memuat `navigate` dan `tab amend` |
| A2 | Waiting | 2 baris isi terakhir | memuat `navigate` dan `esc skip` |
| A3 | Waiting | 8 baris isi terakhir | memuat `do you trust the contents of this project?`, `yes, i trust this folder`, `enter confirm` |
| A4 | Working | 2 baris isi terakhir | `(?m)^\s*─{3,}\s*esc to cancel\b` |
| A5 | Working | 12 baris isi terakhir | satu baris cocok `^\s*[\x{2801}-\x{28FF}]+\s+\S` |

### 5.3 OpenCode

| # | Status | Di mana | Syarat |
|---|---|---|---|
| O1 | Waiting | 3 baris isi terakhir | memuat `enter confirm` atau `esc dismiss` |
| O2 | Waiting | seluruh layar | satu baris cocok `^\s*┃\s+△ Permission required\b`, dan tidak memuat `ctrl+p commands` |
| O3 | Working | 3 baris isi terakhir | satu baris cocok `\besc (?:again to )?interrupt\b\|[■⬝]{4,}` |

Direkam dari OpenCode 2.5.1 di server Debian. Pertanyaan OpenCode menggantikan kotak prompt, jadi
tombolnya ada di baris paling bawah. OpenCode bisa membuka beberapa sesi sekaligus; yang dibaca hanya
sesi yang sedang tampil.

### 5.4 Bila tidak ada yang cocok

Agent dianggap Idle, tetapi perpindahan dari Working atau Waiting baru berlaku setelah dua pemeriksaan
berturut-turut, agar layar yang sedang digambar ulang tidak membuat status berkedip.

## 6. Tampilan

Teks antarmuka berbahasa Inggris seperti bagian lain aplikasi *(Keputusan Claude; sketsa yang disetujui
memakai kata Indonesia)*: `Agents`, `Waiting`, `Working`, `Idle`.

### 6.1 Tab

```
[✳ Release build ◌ ×]  [● Debian ×]
 ✳ Claude Code  Debian             ◌
```

- Nama: judul dari Claude tanpa simbol depannya, atau judul sesi OpenCode tanpa `OC | ` (OpenCode
  memotongnya pada 40 karakter). Bila judul kosong atau hanya `Claude Code` atau `OpenCode`, dan selalu
  untuk Antigravity, dipakai nama agent. *(Keputusan Claude: perilaku judul `agy` belum pernah
  terekam, jadi judulnya tidak dipakai agar path shell tidak muncul sebagai nama tab.)*
- Karakter kontrol dibuang. Dengan Tab Width `Auto`, nama dipotong pada 40 karakter dengan `…`.
- Ikon 14 px menggantikan titik status sambungan; agent hanya ada selama tersambung, jadi titik merah
  selalu kembali saat koneksi putus. Ikon tidak bergerak; saat Idle diredupkan.
- Tanda status 12 px di antara nama dan tombol tutup. Working: lingkaran yang berputar. Waiting: titik.
  Idle: kosong, tetapi tempatnya tetap ada agar tab tidak bergeser.
- Warna tanda status, di tab, baris atas, dan panel *(diminta pemilik 2026-12-25)*: lingkaran `#E5C07B` seperti di
  herdr, disesuaikan di tema terang; titik Waiting memakai warna `error` tema, supaya beda dari Working.
- Di atas terminal yang punya agent ada baris 28 px: ikon, nama agent, nama sesi, dan tanda status di
  ujung kanan. Tidak ada saat layar penuh. *(Lingkaran dan baris ini diminta pemilik 2026-12-25 dari
  gambar herdr; semula ikonnya sendiri yang berputar.)*
- Ikon digambar sendiri untuk aplikasi ini, bukan logo resmi Claude, Antigravity, atau OpenCode.
- Tooltip tab: `<nama sesi> · <nama agent> · <status>`.

### 6.2 Yang tetap memakai nama sesi

Nama sesi (`Tab.title`) tidak diubah; hanya tulisan di tab strip yang berganti. Pemilih node Command
Pane, target Runbook, `Duplicate Tab`, daftar tab di grup sidebar, label layar penuh, dan log tetap
memakai nama sesi, karena nama itulah yang menunjukkan servernya.

### 6.3 Panel Agents

```
Agents 3            ◷
Waiting 1
  ✳ Perbaiki login  2m •
Working 1
  ✳ Release build 11m ◌
Idle 1
  ↥ Antigravity     1h
```

- Menempel di bawah sidebar kiri, hanya di halaman Terminal, tidak pada sidebar ringkas (ikon saja).
  Tingginya paling banyak 45% sidebar, lalu bisa digulir. Tanpa agent, panel tidak ada.
- Urutan status: Waiting, Working, Idle; status tanpa agent tidak ditulis. Di dalam satu status urut
  seperti tab strip (kiri lalu kanan). Ikon, tanda status, dan tooltip sama dengan di tab.
- Judulnya abu-abu seperti `Sessions`, dengan jumlah agent di sampingnya dan ikon jam di ujung kanan, seperti
  herdr-app *(diminta pemilik 2026-12-25)*. Seperti di herdr, jam itu tombol urutan: `Priority` (per status, awalnya
  ini) atau `By group` (per grup sesuai urutan sidebar, `Lainnya` terakhir; di dalam grup per status; agent di dua
  grup hanya di grup pertama). Kuncinya `agents_by_group`, hanya ditulis saat `By group`.
- Tiap baris menampilkan sudah berapa lama agent berada di statusnya: `<1m`, `11m`, `2h`, `3d`, dibulatkan
  ke bawah. Sama dengan herdr-app 0.1.21 *(diminta pemilik 2026-12-25)*, kecuali waktunya tidak disimpan
  setelah aplikasi ditutup, karena sesinya ikut berakhir. Selama ada agent, waktunya digambar ulang tiap
  30 detik; tanpa agent, tidak ada kerja (§2).
- Mencakup tab yang disembunyikan pilihan grup. Klik membuka tabnya; bila tab itu tersembunyi, semua
  tab ditampilkan lagi. Target broadcast **tidak** ikut berubah.

### 6.4 Animasi

Pengecualian dari aturan "tanpa animasi", atas permintaan pemilik (2026-12-25), hanya untuk lingkaran
agent yang Working: 8 langkah per putaran, 125 ms per langkah, satu jam untuk semua lingkaran, dan berhenti saat
tidak ada yang Working. Tidak ada pengaturan untuk mematikannya.

### 6.5 Suara

Aturan herdr, disetujui pemilik 2026-12-25, dengan satu perbedaan: "selesai" berbunyi juga saat agent sedang
dilihat. Di herdr ia diam saat itu; pemilik melaporkannya sebagai galat pada hari yang sama.

| Perubahan status | Suara |
|---|---|
| apa pun → Waiting | "butuh jawaban", langsung |
| Working atau Waiting → Idle | "selesai", setelah 1 detik tetap Idle |
| lainnya, termasuk agent keluar atau koneksi putus | tidak ada |

- Satu kotak di Settings, bagian `Agents`: `Sounds from agents`, awalnya aktif. Kuncinya `agent_sounds`, bukan
  kunci Dart, jadi hanya ditulis ke file saat dimatikan.
- Suaranya dua berkas herdr (Apache-2.0), diubah dari MP3 ke WAV agar Windows memutarnya dari memori.
  Suara baru menggantikan yang masih berbunyi.
- Belum ada: notifikasi, berkas suara sendiri, dan suara di Linux/macOS.

## 7. Letak kode

- `nexus-core/src/agents/`: jenis dan status, aturan (§5), penelusuran proses, pemantau, dan aturan suara. Hasilnya
  lewat `Workspace::agent(id)` dan `WorkspaceEvent::AgentChanged`.
- `nexus-app/src/agents/`: ikon dan nama, isi panel, panel, pemutar suara.
- Dependensi baru di `nexus-core`: `sysinfo` 0.31 (sudah ada di `Cargo.lock` lewat crate lain).
- Aturan yang diambil dari herdr disertai salinan lisensi Apache-2.0 dan catatan bahwa isinya diubah.

## 8. Yang belum terbukti

- `agy` tidak ditemukan di PATH PC pemilik saat dokumen ini ditulis. Aturannya berasal dari catatan
  herdr atas versi 1.1.28 sampai 1.2.17, belum dicoba di NexusFX.
- Judul Claude yang melewati ConPTY dan SSH, serta judul setelah Claude keluar di server pemilik,
  dicek dengan tangan di akhir pembangunan.
