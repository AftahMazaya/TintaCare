# TintaCare

Aplikasi perawatan printer Epson seri L lewat USB: baca dan reset counter bantalan tinta, bersihkan head, tes nozzle, penyetelan mekanik, dan setelan jaringan printer. Ditulis dalam Rust, tampilannya memakai Tauri.

TintaCare tidak dibuat oleh, dan tidak terkait dengan, Epson.

## Yang bisa dilakukan

| Fungsi | Terbukti di printer asli |
|---|---|
| Baca counter, status, riwayat, dan nilai mekanik | Ya, L3250 dengan versi 1. Versi 2 mengirim data yang sama |
| Tes nozzle | Ya, L3250 dengan versi 1 |
| Bersihkan head: kuat dan kuras selang | Ya, L3250 dengan versi 1 |
| Bersihkan head: ringan, sedang, isi tinta awal | Belum |
| Web printer di dalam aplikasi (Windows) | Versi 1 ya. Versi 2 baru diuji dengan salinan halaman L3250, dan login belum dicoba |
| Reset dan pulihkan counter | Belum, baru di printer simulasi |
| Ubah nilai mekanik dan tes jalur kertas | Belum, baru di printer simulasi |
| Cetak gambar tanpa pinggir (ESC/P-R, tanpa driver) | Belum, baru di printer simulasi |
| macOS dan Linux | Belum. Kodenya dikompilasi dan dites otomatis, tapi belum dipakai dengan printer |

## Model

- Reset counter: L1210, L3110, L3150, L3210, L3250, L3251, L3260, L5290
- Pembersihan head bertingkat: L1210, L3210, L3250, L3251, L3260, L5290
- Menu mekanik: L3210, L3250, L3251

Model lain sengaja ditolak, karena alamat memorinya bisa berbeda dan salah tulis bisa merusak printer.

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

PR dari siapa pun diterima. Baca [CONTRIBUTING.md](CONTRIBUTING.md) dulu, terutama bagian "jangan menebak".

## Lisensi

[GPL-3.0](LICENSE). Kamu boleh memakai, mengubah, dan membagikannya, asalkan versi yang kamu bagikan juga membuka kodenya dan tetap mencantumkan pembuatnya. Karya pihak ketiga ada di [PIHAK-KETIGA.md](PIHAK-KETIGA.md).

Dibuat oleh [AftahMazaya](https://github.com/AftahMazaya).
