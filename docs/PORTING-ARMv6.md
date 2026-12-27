# DeckCraft Lite untuk Raspberry Pi ARMv6

Catatan awal • 18 Desember 2026 • [Versi sebelum porting](https://github.com/isutriadi/deckcraft-lite/commit/eb4464a9c14e2cadfcafe7c50e8dcb5b553b926a)

## Keputusan bersama

- Sasaran minimum adalah Raspberry Pi ARMv6 dengan **RAM fisik 256 MB untuk seluruh sistem**. Ulangi pengujian pada 512 MB. Uji satu aplikasi aktif dahulu.
- Gunakan tampilan klasik seperti Office XP. Susun bilah menu, toolbar ringkas, area kerja dan bilah status. Utamakan pintasan keyboard, kontras dan kontrol yang tetap terbaca. Gunakan desain dan ikon orisinal.
- WordCraft dikerjakan lebih dahulu. GridCraft dan DeckCraft masih pada tahap pencatatan. Jangan menganggap ketiga aplikasi sudah mendukung ARMv6.
- Pertahankan fungsi dokumen yang penting. Tentukan pengurangan fitur dari hasil pengukuran. Angka penghematan RAM dan jumlah fitur yang pernah diusulkan masih perkiraan.

## Langkah pertama untuk DeckCraft

1. Periksa `deckcraft-model`, `deckcraft-pptx` dan `deckcraft-render`. Buka presentasi, ubah judul, simpan salinan dan periksa urutan slide serta posisi objek.
2. Utamakan panel slide, kanvas, teks, gambar, bentuk sederhana dan presentasi layar penuh dengan keyboard.
3. Uji presentasi sintetis 5 dan 30 slide dengan teks serta gambar. Ukur waktu pindah slide, puncak RAM saat membuka gambar dan penggunaan memori setelah berulang kali maju dan mundur.
4. Evaluasi cache thumbnail terbatas dan dekode gambar sesuai resolusi layar. Tunda animasi kompleks serta video sampai jalur dasar terukur.

## Rancangan teknis yang perlu diuji

Gunakan Raspberry Pi OS 32-bit dengan X11 ringan sebagai kandidat awal. Kompilasi silang dari PC dengan target Rust `arm-unknown-linux-gnueabihf` dan pustaka sistem dari Raspberry Pi OS ARMv6. Pastikan linker serta seluruh pustaka native cocok dengan ARMv6 dan VFP. Hindari asumsi ARMv7, NEON, ARM64 atau GPU modern. Periksa hasil dengan `file` dan `readelf -A`, lalu jalankan di perangkat asli.

Batasi cache dan pekerjaan latar belakang. Pisahkan fitur yang jarang digunakan bila terbukti bermanfaat. Pertahankan jalur build utama selama eksperimen. Jangan menimpa berkas sumber saat menguji konversi.

## Cara melanjutkan

Pada titik awal ini belum ada hasil build atau benchmark ARMv6. Periksa riwayat commit setelah versi acuan dan baca AGENTS.md. Catat setiap percobaan berikutnya dengan format di bawah. Gunakan dokumen uji sintetis tanpa data pribadi.

| Data | Yang dicatat |
|---|---|
| Versi | Tanggal, commit, perintah build, toolchain dan hasil |
| Perangkat | Model Pi, RAM, OS, alokasi GPU, resolusi, desktop dan swap |
| Beban | Dokumen, ukuran, operasi dan hasil pemeriksaan isi |
| Memori | MemAvailable sebelum dan saat uji, VmRSS, VmHWM, proses pembantu dan aktivitas swap |
| Respons | Waktu mulai, buka, edit dan simpan, minimal tiga pengulangan |
| Kesimpulan | Kegagalan, perubahan yang diukur dan langkah berikutnya |

Periksa `/proc/meminfo`, `/proc/<pid>/status` dan `vmstat 1`. Catat proses yang hidup bersamaan. Target minimum baru terverifikasi setelah alur utama berjalan pada Pi 256 MB tanpa kehilangan data, kehabisan memori atau ketergantungan pada swap yang terus aktif.

## Hasil: Ruztpi DeckCraft, jendela klasik tanpa OpenGL

25 Desember 2026, versi 0.2.0 (ODP sejak 0.3.0, animasi bergerak sejak 0.4.0, komentar, tayangan khusus, garis bantu, gaya gambar, album foto dan beberapa efek per objek sejak 0.5.0). `apps/deckcraft-lite` memakai mesin DeckCraft desktop (PPTX dan ODP, PPT hanya dibuka, tabel, bagan, master, desain)
dengan jendela sendiri bergaya paket kantor sekitar tahun 2000. Program menggambar dengan CPU langsung ke X11,
hanya menggambar ulang dan mengirim bagian layar yang berubah, dan tidak bekerja saat tidak ada kejadian.

```sh
bash ports/armv6/gui.sh               # build, pemeriksaan ARMv6, tes, dan uji jendela
bash ports/armv6/gui.sh --build-only  # tanpa tes
```

Hasilnya satu berkas musl statis (24 MB). Penautnya `rust-lld`: `libgcc` dari paket silang Debian/Ubuntu
dibuat untuk ARMv7, jadi tidak boleh ikut tertaut.

| Diukur | Hasil |
|---|---|
| Cara | `qemu-arm-static -cpu arm1176`, Xvfb 800x600 16-bit tanpa OpenGL. **Belum diuji di Pi 1 asli.** |
| VmHWM, dua slide: tulis, simpan, buka lagi, pertunjukan | 52 MB, termasuk memori QEMU |
| VmHWM setelah ekspor PDF | 96 MB, termasuk memori QEMU |
| Menggambar slide di `deckcraft-cli` | sekitar 0,1 detik, 0,5 detik untuk yang terberat dari delapan |

Yang dipangkas supaya ringan:

- Animasi bergerak digambar dari potongan yang sudah jadi: objek digambar sekali sebelum langkahnya, lalu tiap
  bingkai hanya memindahkan, memperbesar, memutar, memudarkan atau membuka potongan itu dan mengirim kotak yang
  berubah. Teks bisa masuk sekaligus, per paragraf, per kata atau per huruf. Perubahan warna terjadi seketika.
  Langkah yang perlu lebih dari tiga layar potongan, atau yang menganimasikan objek di dalam grup, juga seketika.
  Objek yang diperbesar tampak agak kasar sampai langkahnya selesai.
- Transisi memindahkan potongan gambar yang sudah jadi, paling lama
  setengah detik. Transisi lain di berkas diganti dengan yang terdekat saat diputar.
- Selama objek diseret hanya garis tepinya yang bergerak. Gambar kecil slide dibuat saat pengguna diam.
- PDF memakai 120 titik per inci, bukan 200, karena slide disimpan sebagai gambar dan memorinya ikut naik.
- Suara dan video tidak diputar.

Batas yang diketahui:

- Berkas `.ppt` lama bisa dibuka tetapi tidak bisa disimpan sebagai `.ppt`.
- Kata yang salah eja di catatan tidak ikut ditanyakan. Pemeriksaan ejaan perlu kamus Hunspell.
- Tata letak yang diedit di tampilan master tidak menampilkan teks contoh di kotak yang kosong.

## Catatan terkait

- [wordcraft-lite](https://github.com/isutriadi/wordcraft-lite/blob/main/docs/PORTING-ARMv6.md)
- [gridcraft-lite](https://github.com/isutriadi/gridcraft-lite/blob/main/docs/PORTING-ARMv6.md)
- [deckcraft-lite](https://github.com/isutriadi/deckcraft-lite/blob/main/docs/PORTING-ARMv6.md)
