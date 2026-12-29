import { INKS, machine, pattern, colourSheet, inkSheets, rulerSheet } from './gambar.js';

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const pause = (ms) => new Promise((done) => setTimeout(done, ms));
const number = (value) => (value == null ? 'Tidak terbaca' : value.toLocaleString('id-ID'));
const decimal = (value, digits = 1) => value.toLocaleString('id-ID', { minimumFractionDigits: digits, maximumFractionDigits: digits });

// The nozzle check takes about this long on a real L3250; the printer itself reports nothing.
const CHECK_SECONDS = 40;
const SECONDS_PER_BLANK = 12;

let facts;
let report = null;
let busy = false;
let page = 'kondisi';
let settings = null;
let picture = null;
let webOpen = false;
let webShown = false;

/* ---------- Text, progress and dialogs ---------- */

function say(text, isError = false) {
  $('message').textContent = text;
  $('message').classList.toggle('warn', isError);
}

function setBusy(value) {
  busy = value;
  // A dialog that shows the work has a bar of its own.
  $('progress').hidden = !value || $('dialog').open;
  if (value) $('progress').removeAttribute('value');
  update();
}

/** Runs one job for the printer. Returns null when it failed, after telling why. */
async function run(activity, action) {
  if (busy) return null;
  setBusy(true);
  say(activity);
  try {
    return (await action()) ?? true;
  } catch (error) {
    say(String(error), true);
    return null;
  } finally {
    setBusy(false);
  }
}

function element(tag, text, className) {
  const made = document.createElement(tag);
  if (text != null) made.textContent = text;
  if (className) made.className = className;
  return made;
}

/** Shows a dialog inside the window and returns the value of the button that was pressed. */
function show(title, content, buttons, { closable = true } = {}) {
  const dialog = $('dialog');
  $('dialog-title').textContent = title;
  $('dialog-body').replaceChildren(...[content].flat().map((c) => (typeof c === 'string' ? element('p', c) : c)));
  const answer = new Promise((done) => {
    $('dialog-actions').replaceChildren(...buttons.map(([value, label, isMain]) => {
      const button = element('button', label, isMain ? 'main' : '');
      button.dataset.answer = value;
      button.onclick = () => finish(value);
      return button;
    }));
    const finish = (value) => {
      dialog.oncancel = null;
      dialog.close();
      placeWeb();
      done(value);
    };
    dialog.oncancel = (event) => {
      event.preventDefault();
      if (closable) finish(null);
    };
  });
  if (!dialog.open) dialog.showModal();
  placeWeb();
  // The careful answer gets the keyboard first, so Enter never starts something by accident.
  const quiet = [...$('dialog-actions').children].find((b) => !b.classList.contains('main'));
  (quiet ?? $('dialog-actions').firstElementChild ?? dialog).focus();
  return answer;
}

const confirmed = async (title, content, yes, no = 'Batal') =>
  (await show(title, content, [['yes', yes, true], ['no', no]])) === 'yes';

/** A notification of the operating system, only when the user is looking elsewhere. */
function tell(title, text) {
  if (!document.hasFocus()) invoke('notify', { title, text });
}

/* ---------- Condition ---------- */

function rows(list, entries) {
  $(list).replaceChildren(...entries.map(([name, value]) => {
    const row = element('div');
    row.append(element('dt', name), element('dd', value));
    return row;
  }));
}

function empty(title, text) {
  report = null;
  $('kosong-judul').textContent = title;
  $('kosong-isi').textContent = text;
  open(page);
}

async function findPrinters() {
  const before = $('printers').value;
  if (!report) empty('Mencari printer', 'Memeriksa printer Epson yang tersambung lewat USB.');
  const found = await run('Mencari printer USB...', () => invoke('find_printers'));
  if (!found) return;
  $('printers').hidden = found.length === 0;
  $('printers').replaceChildren(...found.map((p) => new Option(p.model ?? 'Printer sedang sibuk', p.path)));
  if (found.length === 0) {
    empty('Belum ada printer Epson di USB', 'Nyalakan printer dan sambungkan dengan kabel USB, lalu tekan Baca ulang. Counter tidak bisa dibaca lewat Wi-Fi.');
    say('Printer tidak ditemukan.');
    return;
  }
  if (found.some((p) => p.path === before)) $('printers').value = before;
  await readPrinter(found.find((p) => p.path === $('printers').value));
}

async function readPrinter(info) {
  settings = null;
  $('check-pad').checked = $('check-power').checked = false;
  if (!info.model) {
    empty('Printer sedang dipakai program lain', 'Tunggu cetakan selesai dan tutup jendela Epson yang terbuka, lalu tekan Baca ulang.');
    return;
  }
  const word = info.model.toUpperCase().match(/\bL\d{4}\b/)?.[0];
  if (!facts.models.includes(word)) {
    empty(`${info.model} belum didukung`, `TintaCare mengenal ${facts.models.length} model dari keluarga L3250 dan L3110. Model lain tidak disentuh, karena alamat memorinya bisa berbeda.`);
    return;
  }
  const answer = await run(`Membaca counter ${word}...`, () => invoke('read_printer', { path: info.path }));
  if (!answer) {
    empty('Counter belum terbaca', 'Ikuti saran di bagian bawah, lalu tekan Baca ulang.');
    return;
  }
  report = answer;
  showReport();
  say(`Counter terbaca pukul ${report.readAt}.`);
}

/** Reads the counters again after they changed, and keeps the message that explains the change. */
async function readAgain(message) {
  const path = $('printers').value;
  const answer = await run('Membaca ulang counter...', () => invoke('read_printer', { path }));
  if (answer) {
    report = answer;
    showReport();
  }
  say(message + (answer ? '' : ' Tampilannya belum diperbarui. Tekan Baca ulang.'));
}

/** The printer estimates these from its own use. Some models do not, and then there is no number to show. */
function showInks(inks) {
  const known = inks.filter((ink) => ink.level != null);
  $('ink').hidden = inks.length === 0;
  $('tanks').hidden = known.length === 0;
  rows('tanks', known.map((ink) => [ink.name, `Kira-kira ${ink.level}%`]));
  $('tanks').querySelectorAll('dt').forEach((name, i) => {
    const tank = element('span', '', 'tank');
    const fill = element('i');
    fill.style.width = `${known[i].level}%`;
    fill.dataset.color = known[i].color;
    tank.append(fill);
    name.after(tank);
  });
  $('ink-note').textContent = known.length
    ? 'Perkiraan printer dari pemakaian, bukan hasil ukur. Bisa meleset kalau level tidak diatur ulang di printer setelah isi tinta, jadi tetap lihat garis di tangkinya.'
    : 'Printer ini tidak memantau isi tangkinya. Lihat garis di tangki.';
}

function showReport() {
  const { percent, padFull, history } = report;
  $('model').textContent = `Epson ${report.model}, ${report.status.toLowerCase()}`;
  $('percent').textContent = `${decimal(percent, 0)}%`;
  $('pad-ink').style.width = `${Math.min(100, percent)}%`;
  const [title, text] = percent >= 100 || padFull
    ? ['Bantalan sudah penuh', 'Ganti atau keringkan bantalan, lalu reset counter.']
    : percent >= 80
      ? ['Bantalan hampir penuh', 'Siapkan bantalan pengganti sebelum printer berhenti mencetak.']
      : ['Belum perlu direset', 'Bantalan masih punya ruang. Printer bisa dipakai seperti biasa.'];
  $('advice').textContent = title;
  $('advice').classList.toggle('warn', percent >= 80 || padFull);
  $('advice-text').textContent = text;
  showInks(report.inks);
  rows('counters', report.counters.map((c) => [c.name, `${number(c.value)} dari ${number(c.maximum)} (${decimal(c.percent)}%)`]));
  rows('details', [
    ['Lembar tercetak', number(report.pages)],
    ...(report.scans == null ? [] : [['Scan', number(report.scans)]]),
    ...(report.headPasses == null ? [] : [['Gerakan head', number(report.headPasses)]]),
    ['Firmware', report.firmware ?? 'Tidak terbaca'],
    ...(history ? [
      ['Pertama kali mencetak', history.firstPrint ?? 'Tidak tercatat'],
      ['Pembersihan manual', number(history.manual)],
      ['Pembersihan otomatis', number(history.automatic)],
      ['Kuras selang', number(history.flushes)],
      ['Kode error yang pernah muncul', history.errors],
    ] : []),
  ]);
  $('untried').textContent = report.tried
    ? 'Membaca counter di model ini sudah terbukti, tapi resetnya belum pernah dicoba di printer asli.'
    : `TintaCare belum pernah dicoba di ${report.model} asli. Kunci dan alamatnya berasal dari penelitian terbuka, sekelompok dengan ${report.family}.`;
  showLevels();
  open(page);
}

async function reset() {
  if (!await confirmed(`Reset counter ${report.model} ke 0?`, 'Nilai lama dicadangkan dulu dan bisa dipulihkan dari menu Cadangan.', 'Reset ke 0')) return;
  const backup = await run('Mereset counter. Jangan matikan printer.', () => invoke('reset'));
  if (!backup) return;
  $('check-pad').checked = $('check-power').checked = false;
  await readAgain('Counter sudah 0 dan sudah dicek ulang. Matikan printer, tunggu 10 detik, lalu nyalakan lagi.');
}

/* ---------- Care ---------- */

const chosenLevel = () => report?.levels.find((l) => String(l.code) === $('levels').querySelector(':checked')?.value);

function showLevels() {
  const before = chosenLevel()?.code ?? report.levels[0]?.code;
  const legend = $('levels').firstElementChild;
  $('levels').replaceChildren(legend, ...report.levels.map((level) => {
    const label = element('label');
    const input = element('input');
    Object.assign(input, { type: 'radio', name: 'level', value: level.code, checked: level.code === before, onchange: showLevelNote });
    label.append(input, element('b', level.name), element('span', level.description));
    return label;
  }));
  $('no-levels').hidden = report.levels.length > 0;
  $('clean').hidden = report.levels.length === 0;
  showLevelNote();
}

/** What a heavy cleaning would do to the pad, from the rise measured on a real L3250. */
function padAfter(level) {
  return level?.heavy ? report.percent + facts.heavyPercent : null;
}

function showLevelNote() {
  const after = padAfter(chosenLevel());
  $('level-pad').hidden = after == null;
  if (after != null) {
    $('level-pad').textContent = `Bantalan sekarang ${decimal(report.percent, 0)}%. Setelah ini kira-kira ${decimal(after, 0)}%.`
      + (after >= 100 ? ' Tidak muat, jadi ganti bantalannya dulu.' : '');
  }
  update();
}

async function clean(level) {
  const after = padAfter(level);
  const details = level.heavy
    ? [level.description, `Isi bantalan naik dari ${decimal(report.percent, 0)}% ke kira-kira ${decimal(after, 0)}%. Pastikan semua tangki terisi minimal sepertiga, supaya selang tidak kemasukan udara.`]
    : [`${level.description} Proses ini memakai tinta.`];
  if (!await confirmed(`Bersihkan head, tingkat ${level.name.toLowerCase()}?`, [...details, 'Jangan matikan printer sampai selesai.'], 'Mulai membersihkan')) return;
  const ok = await watch('Membersihkan head', `Tingkat ${level.name.toLowerCase()}. Jangan matikan printer dan jangan buka tutupnya.`, level.seconds, () => invoke('clean', { code: level.code }));
  if (!ok) return;
  tell('Pembersihan selesai', 'Cetak tes nozzle untuk melihat hasilnya.');
  await readAgain('Pembersihan selesai.');
  const next = await show('Pembersihan selesai', 'Pasang satu lembar kertas A4, lalu cetak tes nozzle untuk melihat hasilnya.', [['check', 'Cetak tes nozzle', true], ['close', 'Selesai']]);
  if (next === 'check') await nozzleCheck(level);
}

async function nozzleCheck(last = null) {
  const seconds = facts.demo ? 3 : CHECK_SECONDS;
  const ok = await watch('Mencetak tes nozzle', 'Tunggu sampai kertasnya keluar.', null, async () => {
    await invoke('nozzle_check');
    // Asking the printer anything while it prints can jam the sheet, so nothing is sent meanwhile.
    await pause(seconds * 1000);
  });
  if (!ok) return;
  tell('Tes nozzle sudah dicetak', 'Bandingkan hasilnya dengan gambar di TintaCare.');
  const compare = element('div', null, 'compare');
  compare.innerHTML = `<div>${pattern(false)}<b>Utuh</b><span class="note">Semua garis tersambung.</span></div>
    <div>${pattern(true)}<b>Putus</b><span class="note">Ada garis yang hilang.</span></div>`;
  const answer = await show('Mirip yang mana hasil cetaknya?', compare, [
    ['good', 'Semua utuh'], ['broken', 'Ada yang putus'], ['gone', 'Satu warna hilang total'],
  ]);
  say('Tes nozzle selesai.');
  if (answer === 'gone') {
    await show('Jangan dibersihkan berulang kali', [
      'Lihat isi tangki warna yang hilang. Kalau tintanya tidak turun setelah dibersihkan, tinta tidak mengalir ke head, dan membersihkan lagi hanya mengisi bantalan.',
      'Matikan printer 12 jam, lalu cetak tes nozzle sekali lagi. Kalau tetap hilang, minta tukang servis mengecek selang dan damper warna itu dulu, sebelum ganti head.',
    ], [['close', 'Mengerti', true]]);
  }
  if (answer !== 'broken') return;
  const levels = report.levels;
  const light = levels.filter((l) => !l.heavy);
  const index = last ? levels.findIndex((l) => l.code === last.code) + 1 : 0;
  if (index >= light.length) {
    await show('Istirahatkan dulu', 'Tingkat kuat sudah dicoba. Matikan printer sekitar 12 jam, lalu cetak tes nozzle lagi sebelum memakai tingkat yang lebih berat.', [['close', 'Mengerti', true]]);
    return;
  }
  open('perawatan');
  $('levels').querySelectorAll('input')[index].checked = true;
  showLevelNote();
  await clean(levels[index]);
}

/** Shows the printer at work until the action ends. Without `expected` there is no guess about the time. */
async function watch(title, text, expected, action) {
  const picture = machine();
  const bar = element('progress');
  bar.setAttribute('aria-label', 'Kemajuan proses');
  const time = element('div', null, 'time');
  const left = element('span');
  const right = element('b');
  time.append(left, right);
  const clock = (s) => (s >= 60 ? `${Math.floor(s / 60)} menit ${Math.floor(s % 60)} detik` : `${Math.ceil(s)} detik`);
  const started = Date.now();
  const tick = () => {
    const passed = (Date.now() - started) / 1000;
    if (expected && passed < expected) {
      bar.value = passed / expected;
      picture.move(bar.value);
      left.textContent = `Kira-kira ${clock(expected - passed)} lagi`;
      right.textContent = `${Math.floor(bar.value * 100)}%`;
    } else {
      bar.removeAttribute('value');
      picture.move(Math.abs((passed % 6) / 3 - 1));
      left.textContent = `${expected ? 'Lebih lama dari perkiraan' : 'Printer sedang bekerja'}, sudah ${clock(passed)}`;
      right.textContent = '';
    }
  };
  tick();
  const timer = setInterval(tick, 250);
  show(title, [text, picture, bar, time], [], { closable: false });
  let failure = null;
  setBusy(true);
  say(title + '...');
  try {
    await action();
  } catch (error) {
    failure = String(error);
  }
  clearInterval(timer);
  setBusy(false);
  if (failure) {
    say(failure, true);
    tell('Proses berhenti', failure);
    await show('Proses berhenti', failure, [['close', 'Tutup', true]]);
  } else {
    $('dialog').close();
    placeWeb();
  }
  return !failure;
}

/* ---------- Printing ---------- */

const sheet = () => facts.sheets[$('sheet').value];

/** Draws the picture so that it covers the printable area, exactly as it will be printed. */
function draw(canvas, width, height, margin) {
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext('2d', { willReadFrequently: true });
  context.fillStyle = '#fff';
  context.fillRect(0, 0, width, height);
  if (!picture) return context;
  const edge = Math.round(width * margin);
  const [w, h] = [width - 2 * edge, height - 2 * edge];
  const scale = Math.max(w / picture.width, h / picture.height);
  context.save();
  context.beginPath();
  context.rect(edge, edge, w, h);
  context.clip();
  context.imageSmoothingQuality = 'high';
  context.drawImage(picture, edge + (w - picture.width * scale) / 2, edge + (h - picture.height * scale) / 2, picture.width * scale, picture.height * scale);
  context.restore();
  return context;
}

function preview() {
  const { width, height, margin, caution } = sheet();
  draw($('preview'), 380, Math.round(380 * height / width), margin);
  $('sheet-caution').textContent = caution ?? '';
  $('sheet-caution').hidden = !caution;
  update();
}

async function pick() {
  const [file] = $('picture').files;
  if (!file) return;
  try {
    picture = await createImageBitmap(file);
    $('picture-name').textContent = `${file.name}, ${number(picture.width)} x ${number(picture.height)} piksel`;
  } catch {
    picture = null;
    $('picture-name').textContent = 'Gambar ini tidak bisa dibuka. Pakai JPG atau PNG.';
  }
  preview();
}

async function printPicture() {
  const { name, width, height, caution } = sheet();
  if (!await confirmed(`Cetak ke ${name}?`, [...(caution ? [element('p', caution, 'caution')] : []), 'Pasang kertasnya dulu. Jangan matikan printer sampai kertasnya keluar.'], 'Cetak gambar')) return;
  const ok = await watch('Mencetak gambar', 'Gambar dikirim baris demi baris. Tunggu sampai kertasnya keluar.', null, async () => {
    await pause(50);
    const pixels = draw(document.createElement('canvas'), width, height, 0).getImageData(0, 0, width, height).data;
    await invoke('print_image', new Uint8Array(pixels.buffer), {
      headers: { sheet: $('sheet').value, media: $('media').value, quality: $('quality').value },
    });
  });
  if (ok) {
    say('Gambar sudah terkirim. Tunggu kertasnya keluar sebelum menekan tombol lain.');
    tell('Gambar sudah terkirim', 'Tunggu sampai kertasnya keluar.');
  }
}

/** Prints a test sheet through the print dialog of the system, then waits for its queue to empty. */
async function printSheets(kind) {
  const inks = [...$('inks').querySelectorAll(':checked')].map((c) => c.value);
  $('kertas').innerHTML = { warna: colourSheet, ukur: rulerSheet, tinta: () => inkSheets(inks) }[kind]();
  say('Pilih printer di jendela cetak yang terbuka.');
  const closed = new Promise((done) => window.addEventListener('afterprint', done, { once: true }));
  window.print();
  await closed;
  $('kertas').replaceChildren();
  if (facts.demo) {
    say('Mode demo: lembar tes tetap bisa dicetak ke printer mana pun.');
    return;
  }
  setBusy(true);
  let quiet = 0;
  let printed = false;
  // The queue may take a moment to show the document, and empties a little before the sheet is out.
  while (quiet < (printed ? 10 : 4)) {
    await pause(2000);
    const waiting = await invoke('is_printing');
    printed ||= waiting;
    quiet = waiting ? 0 : quiet + 1;
    if (printed) say('Printer sedang mencetak. Tombolnya aktif lagi setelah antreannya kosong.');
  }
  setBusy(false);
  say(printed ? 'Cetakan selesai.' : 'Tidak ada dokumen baru di antrean printer.');
  if (printed) tell('Cetakan selesai', 'Kertasnya sudah keluar.');
}

/* ---------- Mechanics ---------- */

async function loadSettings() {
  const answer = await run('Membaca nilai penyetelan...', () => invoke('adjustments'));
  if (!answer) return;
  settings = answer;
  const groups = Object.groupBy(settings.map((s, index) => ({ ...s, index })), (s) => s.group);
  $('settings').replaceChildren(...Object.entries(groups).map(([name, items]) => {
    const box = element('div', null, 'sheet');
    box.append(element('h2', name), ...items.map((item) => {
      const row = element('div', null, 'setting');
      const label = element('label', item.name);
      const input = element('input');
      Object.assign(input, { id: `set-${item.index}`, value: String(item.value), inputMode: 'numeric', autocomplete: 'off', oninput: checkSettings });
      label.htmlFor = input.id;
      const range = element('span', `Sekarang ${item.value}, dari -${item.limit} sampai ${item.limit}`, 'range');
      range.id = `range-${item.index}`;
      input.setAttribute('aria-describedby', range.id);
      row.append(label, input, element('span', item.description), range);
      return row;
    }));
    return box;
  }));
  checkSettings();
  say('Nilai penyetelan sudah terbaca. Belum ada yang diubah.');
}

/** The changed values by index, or null when one of the inputs is not acceptable. */
function changedSettings() {
  const changes = {};
  let valid = true;
  settings.forEach((item, index) => {
    const input = $(`set-${index}`);
    const text = input.value.trim();
    const same = text === String(item.value);
    const ok = same || (/^-?\d{1,3}$/.test(text) && Math.abs(Number(text)) <= item.limit);
    input.setAttribute('aria-invalid', String(!ok));
    if (!ok) valid = false;
    else if (!same && Number(text) !== item.value) changes[index] = Number(text);
  });
  return valid ? changes : null;
}

function checkSettings() {
  if (!settings) return;
  const changes = changedSettings();
  const count = changes ? Object.keys(changes).length : 0;
  $('save-settings').disabled = busy || count === 0;
  $('undo-settings').disabled = busy || (changes && count === 0);
  $('settings-note').textContent = !changes ? 'Ada angka di luar batas.' : count ? `${count} nilai diubah, belum disimpan.` : '';
}

async function saveSettings() {
  const changes = changedSettings();
  const list = element('ul');
  list.append(...Object.entries(changes).map(([i, value]) => element('li', `${settings[i].name}: ${settings[i].value} menjadi ${value}`)));
  if (!await confirmed('Simpan penyetelan ini ke printer?', [list, 'Nilai lama dicadangkan dulu dan bisa dipulihkan.'], 'Simpan ke printer')) return;
  if (!await run('Menyimpan dan mengecek ulang. Jangan matikan printer.', () => invoke('write_adjustments', { changes }))) return;
  await loadSettings();
  say('Tersimpan dan sudah dicek ulang. Matikan printer 10 detik, lalu nyalakan lagi supaya nilainya dipakai.');
}

async function feedPaper() {
  const sheets = Number($('feed-count').value);
  if (!await confirmed(`Tarik ${sheets} lembar kertas kosong?`, 'Pasang kertas A4 secukupnya dulu, dan jangan menarik kertasnya dengan tangan.', 'Tarik kertas')) return;
  const ok = await watch('Menarik kertas', 'Kertas harus keluar lurus dan satu per satu.', null, async () => {
    await invoke('paper_feed', { sheets });
    await pause((facts.demo ? 2 : sheets * SECONDS_PER_BLANK + 10) * 1000);
  });
  if (ok) say('Tes jalur kertas selesai.');
}

/* ---------- Printer pages ---------- */

function room() {
  const box = $('web-room').getBoundingClientRect();
  return { x: box.x + 1, y: box.y + 1, width: Math.max(1, box.width - 2), height: Math.max(1, box.height - 2) };
}

/** The page of the printer lies above everything here, so it hides while something else needs the room. */
function placeWeb() {
  if (!webOpen) return;
  const visible = page === 'web' && webShown && !$('dialog').open;
  invoke('web_place', { room: visible ? room() : null });
}

function webState(loading) {
  $('web-idle').hidden = webOpen || loading;
  $('web-loading').hidden = !loading;
  document.querySelectorAll('[data-web]').forEach((b) => { b.disabled = !webOpen; });
}

async function openWeb(event) {
  event.preventDefault();
  if (facts.webInside) webState(true);
  try {
    const host = await invoke('web_open', { host: $('web-host').value, room: room() });
    if (!facts.webInside) {
      say(`Halaman ${host} dibuka di browser.`);
      return;
    }
    webOpen = true;
    webState(!webShown);
    say(`Menghubungi ${host}...`);
  } catch (error) {
    webState(false);
    say(String(error), true);
  }
}

async function onWeb({ payload }) {
  if (payload.state === 'loading') {
    webShown = false;
    webState(true);
    placeWeb();
  } else if (payload.state === 'shown') {
    webShown = true;
    webState(false);
    placeWeb();
    say('Perubahan di halaman ini langsung tersimpan di printer.');
  } else if (payload.state === 'refused') {
    say(`Tautan ke ${payload.host ?? 'alamat lain'} tidak dibuka. Bagian ini hanya untuk halaman printer.`, true);
  } else {
    webShown = false;
    webOpen = false;
    placeWeb();
    webState(false);
    $('web-idle').hidden = false;
    if (payload.state === 'failed') say(payload.text, true);
    else await askTrust(payload);
  }
}

async function askTrust({ host, fingerprint, changed }) {
  if (!fingerprint) {
    say('Sertifikat printer tidak terbaca, jadi halamannya tidak dibuka.', true);
    return;
  }
  const mark = element('p');
  mark.append('Sidik sertifikat: ', element('code', fingerprint.match(/.{4}/g).join(' ')));
  const ok = await confirmed(
    changed ? `Sertifikat ${host} berubah` : `Buka halaman printer di ${host}?`,
    [changed
      ? element('p', 'Ini wajar kalau printernya diganti atau baru direset. Kalau tidak, jangan lanjutkan dan jangan masukkan kata sandi.', 'caution')
      : 'Printer memakai sertifikat buatannya sendiri, jadi sistem tidak bisa memastikan alamat ini benar printermu. Lanjutkan hanya di Wi-Fi yang kamu percaya.',
    mark],
    'Buka halamannya');
  if (!ok) {
    say('Halaman tidak dibuka.');
    return;
  }
  webOpen = true;
  webState(true);
  try {
    await invoke('web_trust', { fingerprint });
  } catch (error) {
    say(String(error), true);
  }
}

/* ---------- Backups ---------- */

async function loadBackups() {
  let found = [];
  try {
    found = await invoke('backups');
  } catch (error) {
    say(String(error), true);
  }
  $('backups').replaceChildren(...(found.length ? found.map((backup) => {
    const row = element('li');
    const [, date, time] = backup.name.match(/_(\d{4}-\d\d-\d\d)_(\d\d-\d\d)/) ?? [];
    const text = element('div');
    const when = date ? `${new Date(date).toLocaleDateString('id-ID', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' })}, ${time.replace('-', '.')}` : backup.name;
    text.append(element('b', when), element('span', backup.percent == null ? `${backup.values} nilai penyetelan` : `Counter, bantalan ${decimal(backup.percent)}%`, 'note'));
    const button = element('button', 'Pulihkan');
    button.setAttribute('aria-label', `Pulihkan cadangan ${when}`);
    button.onclick = () => restore(backup.name, when);
    row.append(text, button);
    return row;
  }) : [element('li', 'Belum ada cadangan. Cadangan pertama dibuat saat counter direset atau penyetelan disimpan.')]));
  update();
}

async function restore(name, when) {
  if (!await confirmed('Pulihkan nilai lama?', `Memori printer dikembalikan ke keadaan ${when}. Nilai yang sekarang dicadangkan dulu.`, 'Pulihkan')) return;
  if (!await run('Memulihkan nilai lama. Jangan matikan printer.', () => invoke('restore', { name }))) return;
  settings = null;
  await readAgain('Nilai lama sudah dikembalikan. Matikan printer, tunggu 10 detik, lalu nyalakan lagi.');
}

/* ---------- Pages and start ---------- */

function open(name) {
  page = name;
  const needsPrinter = name !== 'web';
  $('kosong').hidden = !needsPrinter || !!report;
  document.querySelectorAll('[data-panel]').forEach((panel) => {
    panel.hidden = panel.dataset.panel !== name || (needsPrinter && !report);
  });
  document.querySelectorAll('[data-page]').forEach((button) => {
    if (button.dataset.page === name) button.setAttribute('aria-current', 'page');
    else button.removeAttribute('aria-current');
  });
  placeWeb();
  update();
  if (!report || busy) return;
  $('no-mechanics').hidden = report.mechanics;
  $('mechanics').hidden = !report.mechanics;
  if (name === 'mekanik' && report.mechanics && !settings) loadSettings();
  if (name === 'cadangan') loadBackups();
}

/** Which buttons can be pressed right now. */
function update() {
  const after = report && padAfter(chosenLevel());
  const allowed = {
    reset: $('check-pad').checked && $('check-power').checked,
    clean: !!chosenLevel() && !(after >= 100),
    'print-picture': !!picture,
    'print-ink': !!$('inks').querySelector(':checked'),
  };
  document.querySelectorAll('main button:not([data-web]), #refresh, #printers').forEach((button) => {
    if (button.closest('[data-panel="web"]') || button.id.endsWith('-settings')) return;
    button.disabled = busy || allowed[button.id] === false;
  });
  checkSettings();
}

async function begin() {
  facts = await invoke('start');
  $('demo').hidden = !facts.demo;
  $('epson-row').hidden = !facts.epsonTools || facts.demo;
  $('sheet').replaceChildren(...facts.sheets.map((s, i) => new Option(s.name, i)));
  $('inks').replaceChildren(...INKS.map(({ name }) => {
    const label = element('label', null, 'check');
    const input = element('input');
    Object.assign(input, { type: 'checkbox', value: name, onchange: update });
    label.append(input, name);
    return label;
  }));
  $('web-list').replaceChildren(...facts.network.map((p) => new Option(p.name, p.host)));
  $('web-host').value = facts.webHost ?? facts.network[0]?.host ?? '';

  document.querySelectorAll('[data-page]').forEach((b) => { b.onclick = () => open(b.dataset.page); });
  document.querySelectorAll('[data-print]').forEach((b) => { b.onclick = () => printSheets(b.dataset.print); });
  document.querySelectorAll('[data-web]').forEach((b) => {
    b.onclick = () => invoke('web_go', { to: b.dataset.web }).catch((e) => say(String(e), true));
  });
  const actions = {
    refresh: findPrinters, reset, nozzle: () => nozzleCheck(), clean: () => clean(chosenLevel()),
    'print-picture': printPicture, 'save-settings': saveSettings, feed: feedPaper,
    'undo-settings': () => { settings.forEach((s, i) => { $(`set-${i}`).value = String(s.value); }); checkSettings(); },
    memory: async () => {
      const name = await run('Menyalin isi memori, sekitar 1 menit. Jangan mencetak dulu.', () => invoke('save_memory'));
      if (name) say(`Isi memori tersimpan: ${name}`);
    },
  };
  for (const [id, action] of Object.entries(actions)) $(id).onclick = action;
  for (const [id, place] of [['folder', 'folder'], ['github', 'github'], ['epson', 'epson']]) {
    $(id).onclick = () => invoke('open_place', { place }).catch((e) => say(String(e), true));
  }
  $('check-pad').onchange = $('check-power').onchange = update;
  $('picture').onchange = pick;
  $('sheet').onchange = preview;
  $('settings').onsubmit = (event) => event.preventDefault();
  $('web-form').onsubmit = openWeb;
  $('printers').onchange = () => {
    const chosen = $('printers').selectedOptions[0];
    readPrinter({ path: chosen.value, model: /^Printer /.test(chosen.text) ? null : chosen.text });
  };
  new ResizeObserver(placeWeb).observe($('web-room'));
  await listen('progress', ({ payload: [step, total] }) => {
    $('progress').max = total;
    $('progress').value = step;
  });
  await listen('web', onWeb);
  await listen('closing', () => say('Tunggu proses selesai dulu, supaya printer tidak tertinggal di tengah pekerjaan.', true));
  preview();
  open('kondisi');
  await findPrinters();
}

begin().catch((error) => say(String(error), true));
