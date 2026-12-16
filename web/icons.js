const $ = s => document.querySelector(s),
  $$ = s => Array.from(document.querySelectorAll(s));
const esc = x => String(x ?? '').replace(/[&<>"']/g, c => ({
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;'
})[c]);
const paths = {
  home: 'M3 4.5A1.5 1.5 0 0 1 4.5 3H9a1 1 0 0 1 1 1v6H3Z M14 3h6a1 1 0 0 1 1 1v6h-7Z M3 14h7v7H4a1 1 0 0 1-1-1Z M14 14h7v6a1 1 0 0 1-1 1h-6Z',
  queue: 'M8 5h13M8 12h13M8 19h13M3 5h.5M3 12h.5M3 19h.5',
  history: 'M3 11a9 9 0 1 1 2.2 7M3 4v7h6M12 7v5l4 2',
  image: 'M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2M3 17l5-5 4 4 4-6 5 6M8 9a1.2 1.2 0 1 0 0-2.4A1.2 1.2 0 1 0 8 9',
  cloud: 'M6 18a4.5 4.5 0 0 1-.6-9A6.7 6.7 0 0 1 18 8a5 5 0 1 1 .5 10Z',
  upload: 'M12 15V3m-5 5 5-5 5 5M4 14v5a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-5',
  copy: 'M10 8h9q2 0 2 2v9q0 2-2 2h-9q-2 0-2-2v-9q0-2 2-2ZM16 5V4a1 1 0 0 0-1-1H5Q3 3 3 5v10a1 1 0 0 0 1 1h1',
  bolt: 'M13.5 2 4 14h6.5l-1 8L20 9h-7.5Z',
  settings: 'M9 4a1.9 1.9 0 0 0 1.6-1.6h2.8A1.9 1.9 0 0 0 15 4l2 1.2a2 2 0 0 0 2.3.1l1.5 2.6a2 2 0 0 0-1 2v4a2 2 0 0 0 1 2l-1.5 2.7a2 2 0 0 0-2.3.1L15 20a1.9 1.9 0 0 0-1.6 1.6h-2.8A1.9 1.9 0 0 0 9 20l-2-1.3a2 2 0 0 0-2.3-.1l-1.5-2.7a2 2 0 0 0 1-2v-4a2 2 0 0 0-1-2l1.5-2.6a2 2 0 0 0 2.3-.1L9 4M15.6 12a3.6 3.6 0 1 1-7.2 0 3.6 3.6 0 0 1 7.2 0',
  panel: 'M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM9 4v16',
  sun: 'M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5',
  moon: 'M21 13a9 9 0 1 1-10-10 7.5 7.5 0 0 0 10 10Z',
  tray: 'M4 3h16q1 0 1 1v16q0 1-1 1H4q-1 0-1-1V4q0-1 1-1M3 8h18M15 5.5h2M7 12h10M7 16h6',
  pause: 'M8.5 5v14M15.5 5v14',
  play: 'm7 4 13 8-13 8Z',
  up: 'm6 15 6-6 6 6',
  down: 'm6 9 6 6 6-6',
  right: 'm9 6 6 6-6 6',
  arrow: 'M5 12h14m-6-6 6 6-6 6',
  cross: 'M6 6l12 12M6 18 18 6',
  check: 'm4 12 5 5L20 6',
  plus: 'M12 5v14M5 12h14',
  more: 'M5 12h.1M12 12h.1M19 12h.1',
  search: 'M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 0 1 15 0M16 16l5 5',
  trash: 'M4 6h16M9 6V3h6v3M6 6l1 14q0 1 1 1h8q1 0 1-1l1-14M10 10v7M14 10v7',
  retry: 'M3 10a9 9 0 1 1 2 8M3 4v6h6',
  lock: 'M6 10h12q2 0 2 2v7q0 2-2 2H6q-2 0-2-2v-7q0-2 2-2ZM8 10V7a4 4 0 0 1 8 0v3M12 14v3',
  code: 'm7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16',
  folder: 'M3 6q0-2 2-2h5l2 3h7q2 0 2 2v9q0 2-2 2H5q-2 0-2-2Z',
  info: 'M22 12a10 10 0 1 0-20 0 10 10 0 1 0 20 0M12 11v5M12 7.5v.1',
  warn: 'M12 9v4m0 3v.2M10.3 4a2 2 0 0 1 3.4 0l8 14a1.8 1.8 0 0 1-1.7 2.5H4A1.8 1.8 0 0 1 2.3 18Z',
  link: 'M10 13.5a5 5 0 0 0 7 .2l3-3a5 5 0 0 0-7-7l-1.5 1.5M14 10.5a5 5 0 0 0-7-.2l-3 3a5 5 0 0 0 7 7l1.5-1.5',
  swap: 'M5 8h14l-4-4M19 16H5l4 4',
  clipboard: 'M9 5H6a2 2 0 0 0-2 2v12q0 2 2 2h12q2 0 2-2V7q0-2-2-2h-3M10 3h4q1 0 1 1v2q0 1-1 1h-4q-1 0-1-1V4q0-1 1-1M8 13h8M8 17h5'
};
const icon = k => '<svg aria-hidden="true" class="ic" viewBox="0 0 24 24"><path d="' + (paths[k] || paths.info) + '" ' +
    (k === 'more' ? 'stroke-width="3.2"' : k === 'pause' ? 'stroke-width="2.8"' : '') + '/></svg>';
const logo = '<svg viewBox="0 0 44 44" class="logo" aria-hidden="true"><defs><linearGradient id="brand" x1=".2" y1="0" x2=".7" y2="1"><stop stop-color="#968cff"/><stop offset="1" stop-color="#5443da"/></linearGradient></defs><rect x="1" y="1" width="42" height="42" rx="12" fill="url(#brand)"/><rect x="8" y="10" width="22" height="24" rx="5" fill="#fff" opacity=".46" transform="rotate(-12 19 22)"/><rect x="13" y="10" width="22" height="25" rx="5" fill="white" transform="rotate(6 24 22)"/><path d="M24 28V17m-4 4 4-4 4 4" stroke="#6a58e9" stroke-width="2.6" stroke-linejoin="round" fill="none" stroke-linecap="round"/></svg>';
// All illustration assets are generated locally. The design is self-contained.

function rand(seed = 1) {
  return () => (seed = Math.imul(seed, 1664525) + 1013904223 >>> 0) / 4294967296;
}
const times = (n, cb) => Array.from({
    length: n
  }, (_, i) => cb(i)).join(''),
  uri = s => 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(s);
const lin = (id, colors, x = 0) => '<linearGradient id="' + id + '" x2="' + x + '" y2="1">' + colors.map((c, i) => '<stop offset="' +
    i / (colors.length - 1) + '" stop-color="#' + c + '"/>').join('') + '</linearGradient>';

function svg(w, h, body, grain = 0) {
  return uri('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ' + w + ' ' + h + '" width="' + w + '" height="' + h +
      '" preserveAspectRatio="xMidYMid slice">' + body +
      (grain ? '<filter id="g"><feTurbulence type="fractalNoise" baseFrequency=".87" numOctaves="3" stitchTiles="stitch"/></filter><rect width="100%" height="100%" opacity="' +
      grain + '" filter="url(#g)" style="mix-blend-mode:multiply"/>' : '') + '</svg>');
}
const shape = (d, c, opacity = 1) => '<path d="' + d + '" fill="' + c + '" opacity="' + opacity + '"/>',
  circle = (x, y, r, c, o = 1) => '<circle cx="' + x + '" cy="' + y + '" r="' + r + '" fill="' + c + '" opacity="' + o + '"/>',
  rect = (x, y, w, h, c, o = 1, r = 0) => '<rect x="' + x + '" y="' + y + '" width="' + w + '" height="' + h + '" rx="' + r +
      '" fill="' + c + '" opacity="' + o + '"/>',
  poly = (points, c) => shape('M' + points.map(a => a.map(Math.round).join(' ')).join('L') + 'Z', c);

function ridge(points, w, h, color, rng, rough = 1, trees = 0) {
  const y = x => {
    let i = 1;
    while (i < points.length - 1 && x > points[i][0]) i++;
    let [a, b] = points[i - 1],
      [c, d] = points[i];
    return b + (d - b) * (x - a) / (c - a) + rough * (Math.sin(x / 24) * 4 + Math.sin(x / 8) * 1.6 + Math.sin(x / 3) * .8 + (rng() - .5) * 2);
  };
  let d = 'M0 ' + h;
  for (let x = 0; x <= w; x += 2) {
    let a = Math.round(y(x));
    d += 'L' + x + ' ' + a;
    if (trees && rng() > .28) {
      let s = Math.floor(trees * (.2 + rng() * .8));
      d += 'l1 -' + s + ' 1 ' + s;
    }
  }
  return shape(d + 'L' + w + ' ' + h + 'Z', color);
}

function fir(x, y, s, fill) {
  return '<g transform="translate(' + x + ' ' + y + ') scale(' + s / 100 + ')" fill="' + fill +
      '"><path d="M-2 0V-22L-24-17L-12-28L-20-26L-10-40L-17-38L-7-52L-12-50L-4-65L-8-62L-3-77L-5-75L0-100L6-74L4-76L11-61L5-64L15-47L9-50L19-34L11-37L22-22L16-24L25-15L2-21V0Z"/></g>';
}

function bannerArt() {
  let r = rand(171),
    s = '<defs>' + lin('sky', ['bcbcf5', 'e2d1fb', 'ffdcca', 'fff1db']) + lin('lake', ['ecd5ec', 'cdc4f9', 'afa6ee']) +
        lin('f', ['8177d5', 'afa0ec']) + lin('front', ['514799', '40368a']) +
        '<radialGradient id="halo"><stop stop-color="#fffbe2"/><stop offset="1" stop-color="#ffdabd" stop-opacity="0"/></radialGradient></defs>' +
        rect(0, 0, 1000, 200, 'url(#sky)') + circle(770, 81, 149, 'url(#halo)') + circle(770, 81, 35, '#fff8e6');
  s += times(14, i => {
    let x = 422 + r() * 535,
      y = r() * 75,
      w = r() * 116;
    return '<path d="M' + x + ' ' + y + 'q' + w / 2 + ' -3 ' + w + ' 0" stroke="white" opacity=".27" stroke-width="1.2" fill="none"/>';
  });
  s += ridge([[0, 85], [428, 53], [511, 82], [580, 56], [616, 73], [660, 68], [760, 101], [844, 70], [899, 85], [990, 39], [1000, 52]], 1000, 151, '#c2b5ec', r, 1.1);
  s += ridge([[0, 100], [380, 54], [476, 105], [520, 92], [567, 100], [645, 81], [713, 106], [757, 114], [842, 89], [887, 73], [945, 83], [1000, 59]], 1000, 142, '#a79ee4', r, 1);
  s += ridge([[0, 99], [402, 64], [484, 92], [538, 84], [617, 115], [690, 116], [743, 135], [817, 108], [894, 100], [958, 81], [1000, 94]], 1000, 140, 'url(#f)', r, .7, 4);
  s += rect(0, 137, 1000, 63, 'url(#lake)') + poly([[760, 137], [783, 137], [829, 200], [713, 200]], '#f0d3e5');
  s += times(135, i => {
    let y = 137 + r() * 62,
      x = 410 + r() * 580;
    return rect(x, y, r() * 45 + .8, r() * 1.4 + .25, r() > .47 ? '#fff1ed' : '#918bdd', r() * .41);
  });
  s += times(43, i => {
    let y = r() * 60;
    return rect(749 + r() * 27 - y * .45, 137 + y, r() * 24 + y * .78 + 6, 1.4, '#fff5db', .73 - y * .007);
  });
  s += ridge([[0, 113], [392, 84], [507, 106], [573, 126], [625, 145], [680, 150], [1000, 152]], 680, 153, '#8178cf', r, .36, 5);
  s += '<g transform="translate(1000 0) scale(-1 1)">' +
      ridge([[0, 70], [60, 87], [112, 118], [161, 137], [189, 141], [215, 146]], 214, 146, '#7970c1', r, .6, 9) + '</g>';
  s += times(75, i => {
    let x = 810 + r() * 190;
    return fir(x, 151 - (x - 810) * .25, 5 + r() * (x - 805) * .14, '#655bb1');
  });
  s += shape('M802 151Q866 140 895 119L968 105 1000 77V153Z', '#655bb1');
  s += shape('M360 115L474 120Q579 162 628 164L701 186L742 200H290Z', '#796bcb') + times(60, i => {
    let x = 495 + r() * 202;
    return fir(x, 139 + (x - 495) * .27, r() * 30 + 6, '#796bcb');
  });
  s += shape('M758 201Q801 189 844 174T940 136L1000 104V202Z', 'url(#front)') + times(110, i => {
    let x = 795 + r() * 213;
    return fir(x, 204 - (x - 795) * .39, 8 + r() * (x - 795) * .29, '#514798');
  }) + times(19, i => {
    let x = 875 + r() * 140;
    return fir(x, 208 - r() * 16, 25 + r() * (x - 865) * .63, '#382f79');
  }) + shape('M830 201L1000 154V201Z', '#382f79');
  s += '<g transform="translate(720 158)"><path d="M-8 0h17l-3 3H-5Z" fill="#554981"/><path d="M0-20V-1H-8Z M2-15L8-1H2Z" fill="#fffdf5"/><path d="M-3 4h9l-6 13Z" fill="#fff" opacity=".33"/></g>';
  s += times(5, i => '<path transform="translate(' + [623, 656, 683, 670, 642][i] + ' ' + [39, 47, 29, 58, 23][i] + ') scale(' +
      [.65, .84, .58, .48, .4][i] + ')" d="M-8-2Q-2-2 0 1Q2-3 8-4" stroke="#635793" stroke-width="1.8" fill="none"/>');
  return svg(1000, 200, s, .095);
}
const banner = bannerArt();
