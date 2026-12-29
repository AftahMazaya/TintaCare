# Ikut mengembangkan TintaCare

PR dari siapa pun diterima. Alurnya:

1. Fork repo ini, buat cabang baru, lalu kerjakan perubahannya.
2. Jalankan `cargo test -p mesin` dan coba aplikasinya dengan `--demo`.
3. Kirim PR ke `main`. GitHub mengompilasi dan mengetesnya di Windows dan Linux. macOS dites setelah perubahan masuk `main`, dan rilis hanya terbit kalau ketiganya lulus.
4. Setelah semua tes lulus dan pemilik repo menyetujui, PR digabungkan otomatis.

Kalau PR diubah setelah disetujui, persetujuannya hilang dan perlu diperiksa lagi.

## Cabang dan rilis

- `main` selalu siap dirilis dan tidak diubah langsung.
- Satu cabang untuk satu urusan. Awali namanya dengan `fitur/`, `perbaikan/`, atau `dokumen/`, misalnya `fitur/dukung-l4260`.
- Cabang dihapus otomatis setelah digabungkan.
- Rilis dibuat pemilik repo dengan tag versi, misalnya `v2.1.0`. Paketnya lalu dibuat dan diterbitkan otomatis.

## Aturan khusus: jangan menebak

Aplikasi ini bisa menulis memori printer, dan alamat yang salah bisa merusaknya. Karena itu:

- Alamat, kunci, atau perintah baru harus disertai asalnya: rekaman dari printer asli, dokumentasi, atau penelitian yang bisa dibaca. Sebutkan juga model dan firmware yang dipakai mencoba.
- Jangan menambahkan model hanya karena namanya mirip dengan model yang sudah didukung.
- Tiap penulisan ke memori harus lewat jalur yang sudah ada: cadangkan, tulis, baca ulang.
- Perubahan di folder `mesin` harus punya tes yang memakai printer simulasi.
- Jangan mengirim nomor seri, alamat jaringan, atau rekaman yang memuatnya.

## Lisensi

Dengan mengirim PR, kamu setuju perubahanmu diterbitkan dengan lisensi GPL-3.0 yang sama.
