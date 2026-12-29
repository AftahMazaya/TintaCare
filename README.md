# TintaCare

[![Build](https://github.com/AftahMazaya/TintaCare/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/AftahMazaya/TintaCare/actions/workflows/build.yml)

Aplikasi perawatan printer Epson seri L lewat USB: baca dan reset counter bantalan tinta, bersihkan head, tes nozzle, penyetelan mekanik, dan setelan jaringan printer. Ditulis dalam Rust, tampilannya memakai Tauri.

TintaCare tidak dibuat oleh, dan tidak terkait dengan, Epson.

## Yang bisa dilakukan

| Fungsi | Terbukti di printer asli |
|---|---|
| Baca counter, status, riwayat, dan nilai mekanik | Ya, L3250 dengan versi 1. Versi 2 mengirim data yang sama |
| Perkiraan isi tangki tinta | Belum. L3250 asli ternyata tidak memantau tangkinya. Model yang memantau, misalnya L5290, perlu dicoba |
| Tes nozzle | Ya, L3250 dengan versi 1 |
| Bersihkan head: kuat dan kuras selang | Ya, L3250 dengan versi 1 |
| Bersihkan head: ringan, sedang, isi tinta awal | Belum |
| Web printer di dalam aplikasi (Windows) | Versi 1 ya. Versi 2 baru diuji dengan salinan halaman L3250, dan login belum dicoba |
| Reset dan pulihkan counter | Belum, baru di printer simulasi |
| Ubah nilai mekanik dan tes jalur kertas | Belum, baru di printer simulasi |
| Cetak gambar tanpa pinggir (ESC/P-R, tanpa driver) | Belum, baru di printer simulasi |
| macOS dan Linux | Belum. Kodenya dikompilasi dan dites otomatis, tapi belum dipakai dengan printer |

## Model

Yang benar-benar pernah dipakai dengan printer asli baru **L3250**. Model lain di bawah ini memakai kunci dan alamat yang sama persis menurut penelitian reinkpy, dan aplikasinya menandai kalau modelmu belum pernah dicoba.

- Baca dan reset counter, keluarga L3250 (78 model): L1210, L1216, L1218, L1219, L1230, L1236, L1238, L1239, L1250, L1256, L1258, L1259, L1270, L1276, L1278, L1279, L3200, L3201, L3203, L3205, L3206, L3207, L3208, L3209, L3210, L3211, L3213, L3215, L3216, L3217, L3218, L3219, L3230, L3231, L3233, L3235, L3236, L3237, L3238, L3239, L3250, L3251, L3253, L3255, L3256, L3257, L3258, L3259, L3260, L3261, L3263, L3265, L3266, L3267, L3268, L3269, L3270, L3271, L3273, L3275, L3276, L3277, L3278, L3279, L3280, L3281, L3283, L3285, L3286, L3287, L3288, L3289, L5290, L5296, L5298, L5310, L5316, L5318
- Baca dan reset counter, keluarga L3110 (34 model): L1110, L1118, L1119, L3100, L3101, L3104, L3105, L3106, L3107, L3108, L3109, L3110, L3111, L3114, L3115, L3116, L3117, L3118, L3119, L3150, L3151, L3152, L3153, L3156, L3158, L3160, L3161, L3163, L3165, L3166, L3168, L5190, L5196, L5198
- Pembersihan head bertingkat: L1210, L3210, L3250, L3251, L3260, L5290
- Menu mekanik: L3210, L3250, L3251

Model lain sengaja ditolak, karena kunci atau alamat memorinya berbeda dan salah tulis bisa merusak printer. Kalau modelmu berhasil dipakai, [kabari lewat Issue](https://github.com/AftahMazaya/TintaCare/issues/new?template=laporan-printer.yml) supaya bisa ditandai terbukti.

## Sebelum mereset counter

Reset hanya mengubah angka. Tinta di bantalan tetap ada. Ganti atau keringkan bantalannya dulu, supaya tinta tidak bocor dari bawah printer.

## Pengaman

- Hanya alamat yang terdaftar untuk model itu yang bisa ditulis.
- Tiap perubahan dicadangkan dulu ke `Dokumen/TintaCare/Cadangan`, ditulis, lalu dibaca ulang. Kalau satu saja gagal, semuanya dikembalikan.
- Cadangan hanya berlaku untuk unit printer yang sama. Nomor seri tidak disimpan, hanya sidiknya.
- Perintah ditolak selama printer bekerja atau masih ada dokumen di antrean cetak.
- Web printer hanya membuka alamat yang dipilih lewat HTTPS, dan memeriksa sidik sertifikatnya. Halaman itu tidak bisa memanggil perintah aplikasi.
- Aplikasi tidak mengirim data ke internet. Rinciannya di bagian [Privasi](#privasi).

## Menjalankan

Unduh dari halaman Releases, atau bangun sendiri (di bawah). Tambahkan `--demo` untuk mencoba semua fungsi dengan printer simulasi.

Aplikasinya belum ditandatangani, jadi Windows SmartScreen dan macOS Gatekeeper bisa menampilkan peringatan.

**Linux:** paket `.deb` memasang aturan izin USB. Kalau memakai AppImage, salin `aplikasi/linux/70-tintacare.rules` ke `/etc/udev/rules.d/`, lalu cabut dan pasang lagi kabel USB-nya.

## Membangun sendiri

Butuh Rust 1.90 atau lebih baru. Di Linux juga butuh `libwebkit2gtk-4.1-dev` dan `librsvg2-dev`.

```
cargo test -p mesin
cargo build --release -p tintacare
```

Hasilnya di `target/release`.

## Isi folder

- `mesin`: semua urusan printer, tanpa tampilan. Bisa dipakai sendiri sebagai pustaka.
- `aplikasi`: jendela, perintah, dan halaman web printer.
- `aplikasi/tampilan`: HTML, CSS, dan JavaScript tanpa kerangka kerja.

## Sumber

Alamat memori dan kunci model berasal dari penelitian terbuka [reinkpy](https://codeberg.org/atufi/reinkpy) dan [epson_print_conf](https://github.com/Ircama/epson_print_conf). Susunan ESC/P-R mengikuti [python-epson](https://github.com/ezrec/python-epson).

## Memeriksa keaslian

Unduh hanya dari halaman Releases repo ini. Tiap berkas punya bukti build dari GitHub, yang bisa dicek dengan [GitHub CLI](https://cli.github.com):

```
gh attestation verify TintaCare.exe --repo AftahMazaya/TintaCare
```

## Privasi

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

- Tidak ada akun, iklan, statistik pemakaian, atau pemeriksaan versi baru.
- Aplikasi hanya menghubungi printer yang kamu pilih, lewat USB atau alamat jaringan yang kamu masukkan.
- Cadangan disimpan di `Dokumen/TintaCare`. Di Windows, CSS dan gambar halaman web printer disimpan di komputer paling lama 7 hari.
- Tampilan aplikasi memakai komponen web milik sistem. Di Windows itu Microsoft Edge WebView2, yang mengikuti [kebijakan privasi Microsoft](https://privacy.microsoft.com/privacystatement). Kalau komponen itu belum ada, pemasang mengunduhnya dari Microsoft.

## Menghapus aplikasi

- **Windows:** Setelan > Aplikasi > TintaCare > Hapus instalan. Untuk versi tanpa pemasang, cukup hapus `TintaCare.exe`.
- **macOS:** pindahkan TintaCare dari folder Aplikasi ke Sampah.
- **Linux:** hapus lewat pengelola paket, atau hapus berkas AppImage beserta `/etc/udev/rules.d/70-tintacare.rules`.

Cadangan di `Dokumen/TintaCare` sengaja tidak ikut terhapus. Di Windows, simpanan halaman web printer ada di `%LOCALAPPDATA%\io.github.aftahmazaya.tintacare`. Keduanya boleh dihapus sendiri.

## Code signing policy

Status: not signed yet. We are preparing an application to SignPath Foundation. Once it is accepted, Windows releases will use free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- Committers and reviewers: [AftahMazaya](https://github.com/AftahMazaya)
- Approvers: [AftahMazaya](https://github.com/AftahMazaya)
- Privacy policy: see [Privasi](#privasi)

Only files built from this repository by GitHub Actions will be signed, and every release needs manual approval. Changes from other contributors are reviewed before they are merged.

## Ikut mengembangkan

TintaCare ingin jadi satu aplikasi perawatan untuk semua printer. Sekarang baru sampai Epson seri L, dan yang pernah dicoba dengan printer asli baru L3250. Punya printer lain? Lihat [apa yang bisa kamu bantu](https://github.com/AftahMazaya/TintaCare/issues/6), atau [laporkan hasilnya di printermu](https://github.com/AftahMazaya/TintaCare/issues/new?template=laporan-printer.yml).

PR dari siapa pun diterima. Baca [CONTRIBUTING.md](CONTRIBUTING.md) dulu, terutama bagian "jangan menebak".

## Lisensi

[GPL-3.0](LICENSE). Kamu boleh memakai, mengubah, dan membagikannya, asalkan versi yang kamu bagikan juga membuka kodenya dan tetap mencantumkan pembuatnya. Karya pihak ketiga ada di [PIHAK-KETIGA.md](PIHAK-KETIGA.md).

Dibuat oleh [AftahMazaya](https://github.com/AftahMazaya).
