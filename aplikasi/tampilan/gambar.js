// Drawings: the printer at work, the nozzle pattern, and the test sheets that get printed.

// The real ink colours, because the user compares the pattern with the printed sheet.
const PATTERN_INKS = ['#202020', '#009fd6', '#d01c7e', '#f0c000'];

export const INKS = [
  { name: 'Hitam', rgb: [0, 0, 0] },
  { name: 'Cyan', rgb: [0, 255, 255] },
  { name: 'Magenta', rgb: [255, 0, 255] },
  { name: 'Kuning', rgb: [255, 255, 0] },
];

/** The printer at work. Move the head with `move(0..1)`. */
export function machine() {
  const drops = PATTERN_INKS.map((ink, i) =>
    `<path fill="${ink}" d="M${64 + i * 12} 83l3.500 6a4 4 0 1 1-7 0z"/>`).join('');
  const holder = document.createElement('div');
  holder.innerHTML = `<svg class="machine" viewBox="0 0 320 148" aria-hidden="true" stroke="#17232B" stroke-width="2">
    <rect x="92" y="4" width="136" height="34" fill="#fff"/>
    <rect x="24" y="34" width="272" height="84" rx="8" fill="#E6EBEE"/>
    <rect x="48" y="50" width="224" height="50" fill="#fff"/>
    <path d="M48 62h224" stroke-width="3"/>
    <rect x="76" y="108" width="168" height="36" fill="#fff"/>
    <g class="head" stroke="none"><rect x="54" y="54" width="56" height="26" rx="3" fill="#17232B"/>${drops}</g>
  </svg>`;
  const picture = holder.firstElementChild;
  const head = picture.querySelector('.head');
  picture.move = (part) => { head.style.transform = `translateX(${156 * Math.min(1, Math.max(0, part))}px)`; };
  return picture;
}

/** The nozzle check, complete or with the gaps of blocked nozzles. */
export function pattern(broken) {
  const missing = (ink, line) => broken && (
    (ink === 0 && ((line >= 14 && line <= 19) || line === 33 || line === 34))
    || (ink === 1 && ((line >= 26 && line <= 37) || line === 7))
    || (ink === 2 && (line === 10 || line === 11 || (line >= 44 && line <= 47))));
  let lines = '';
  PATTERN_INKS.forEach((ink, i) => {
    let path = '';
    for (let line = 0; line < 54; line++) {
      if (!missing(i, line)) path += `M${14 + i * 62 + (line % 6) * 8.6} ${12 + line * 3.1}h8.6`;
    }
    lines += `<path d="${path}" stroke="${ink}" stroke-width="2"/>`;
  });
  return `<svg viewBox="0 0 268 188" aria-hidden="true">${lines}</svg>`;
}

const paper = (body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 210 297" font-family="Segoe UI, system-ui, sans-serif">${body}</svg>`;
const words = (x, y, size, text, more = '') => `<text x="${x}" y="${y}" font-size="${size}" ${more}>${text}</text>`;
const colour = (rgb) => `rgb(${rgb.join()})`;

/** One solid field and ten tones per ink, inside a frame that shows skew and margins. */
export function colourSheet() {
  let body = words(19, 25, 6, 'Tes warna TintaCare')
    + words(19, 32, 3.4, 'Bidang warna harus rata tanpa garis putih. Bingkai harus lurus dan sejajar tepi kertas.')
    + '<rect x="15" y="15" width="180" height="267" fill="none" stroke="#000" stroke-width=".25"/>';
  [1, 2, 3, 0].forEach((index, row) => {
    const { name, rgb } = INKS[index];
    const top = 41 + row * 59;
    body += words(19, top, 3.8, name) + `<rect x="19" y="${top + 3}" width="172" height="32" fill="${colour(rgb)}"/>`;
    for (let i = 0; i < 10; i++) {
      const tone = rgb.map((c) => Math.round(255 - (255 - c) * (i + 1) / 10));
      body += `<rect x="${19 + i * 17.2}" y="${top + 38}" width="17.200" height="12" fill="${colour(tone)}"/>`;
    }
  });
  return paper(body);
}

/** Full pages of single inks. The caption uses the same ink, so a page never needs a second one. */
export function inkSheets(names) {
  return INKS.filter((ink) => names.includes(ink.name)).map(({ name, rgb }) =>
    paper(words(12, 17, 4, name, `fill="${colour(rgb)}"`)
      + `<rect x="12" y="20" width="186" height="265" fill="${colour(rgb)}"/>`)).join('');
}

/** Rulers from every edge, long lines and an even field, to judge the mechanical settings by eye. */
export function rulerSheet() {
  const ruler = (from, vertical, flip) => {
    let path = '';
    let numbers = '';
    for (let mm = 4; mm <= 24; mm++) {
      const size = mm % 5 === 0 ? 7 : 4;
      const at = flip ? (vertical ? 297 : 210) - mm : mm;
      path += vertical ? `M${from} ${at}h${size}` : `M${at} ${from}v${size}`;
      if (mm % 5 === 0) {
        numbers += vertical ? words(from + 8, at + 1.1, 3, mm) : words(at, from + 10.5, 3, mm, 'text-anchor="middle"');
      }
    }
    return `<path d="${path}" stroke="#000" stroke-width=".15"/>${numbers}`;
  };
  const upright = (left, ink) =>
    `<path d="${Array.from({ length: 12 }, (_, i) => `M${left + i * 5} 92v70`).join('')}" stroke="${ink}" stroke-width=".3"/>`;
  return paper(
    words(40, 30, 6, 'Lembar ukur TintaCare')
    + words(40, 37, 3.4, 'Angka di penggaris adalah jarak dari tepi kertas dalam milimeter.')
    + words(40, 42, 3.4, 'Ukur dengan penggaris asli. Selisihnya menunjukkan geseran cetak.')
    + ruler(105, true, false) + words(116, 8, 3, 'TOF, tepi atas')
    + ruler(105, true, true) + words(116, 292, 3, 'BOF, tepi bawah')
    + ruler(60, false, false) + words(4, 58, 3, 'First dot, tepi kiri')
    + ruler(60, false, true) + words(206, 58, 3, 'Tepi kanan', 'text-anchor="end"')
    + words(20, 86, 3.8, 'Bi-D: garis tegak harus lurus, tidak bergerigi atau terlihat dobel.')
    + upright(20, '#000') + upright(84, '#0ff') + upright(148, '#f0f').replace('M203 92v70', '')
    + words(20, 176, 3.8, 'PF: bidang abu-abu harus rata, tanpa garis mendatar terang atau gelap.')
    + '<rect x="20" y="180" width="170" height="60" fill="#8c8c8c"/>'
    + words(20, 252, 3.8, 'Kemiringan: ukur jarak garis ini ke tepi atas kertas di kedua ujungnya. Harus sama.')
    + '<path d="M10 257h190" stroke="#000" stroke-width=".25"/>');
}
