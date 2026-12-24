// Icônes de NyxGuard, rendues sans dépendance : le logo de Nyx (lune +
// vague), chemins SVG EXACTS de l'icône de Nyx — jamais redessinés :
//   lune  : M52.62,26.04 A24,24 0 1,0 75.12,61.4 A21,21 0 0,1 52.62,26.04 Z
//   vague : M34,80 Q39,75 44,80 T54,80 T64,80 T74,80 (trait 5, bouts ronds)
// dans la boîte 20 20 70 70 (celle de la maquette). Rendu : aplatissement
// des arcs et courbes, remplissage par balayage et trait par distance,
// sur-échantillonnage 8×8, PNG RGBA (zlib de Node).
import { deflateSync } from 'node:zlib';
import { crc32 } from './zip.mjs';

export const MOON_PATH = 'M52.62,26.04 A24,24 0 1,0 75.12,61.4 A21,21 0 0,1 52.62,26.04 Z';
export const WAVE_PATH = 'M34,80 Q39,75 44,80 T54,80 T64,80 T74,80';
export const VIEWBOX = [20, 20, 70, 70];

// Couleurs de Nyx : nébuleuse (lune) et aurore (vague) ; gris « pause ».
export const PALETTES = {
  on: { moon: [0x9d, 0x6e, 0xf7, 255], wave: [0x4a, 0xf2, 0xc8, 255] },
  off: { moon: [0x8f, 0x96, 0xbf, 235], wave: [0x8f, 0x96, 0xbf, 150] },
};

function tokens(d) {
  return d.match(/[MAQTZ]|-?\d*\.?\d+/gi);
}

// Arc SVG (paramètres d'extrémités) → points (spécification SVG, F.6.5).
function arcPoints(x1, y1, rx, ry, phi, fa, fs, x2, y2) {
  const rad = (phi * Math.PI) / 180;
  const cos = Math.cos(rad), sin = Math.sin(rad);
  const dx = (x1 - x2) / 2, dy = (y1 - y2) / 2;
  const x1p = cos * dx + sin * dy, y1p = -sin * dx + cos * dy;
  const lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
  if (lambda > 1) { rx *= Math.sqrt(lambda); ry *= Math.sqrt(lambda); }
  const num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
  const den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
  let co = Math.sqrt(Math.max(0, num / den));
  if (fa === fs) co = -co;
  const cxp = (co * rx * y1p) / ry, cyp = (-co * ry * x1p) / rx;
  const cx = cos * cxp - sin * cyp + (x1 + x2) / 2;
  const cy = sin * cxp + cos * cyp + (y1 + y2) / 2;
  const ang = (ux, uy, vx, vy) => {
    const a = Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
    return a;
  };
  const t1 = ang(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry);
  let dt = ang((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
  if (!fs && dt > 0) dt -= 2 * Math.PI;
  if (fs && dt < 0) dt += 2 * Math.PI;
  const n = Math.max(16, Math.ceil((Math.abs(dt) * Math.max(rx, ry)) / 0.5));
  const pts = [];
  for (let i = 1; i <= n; i++) {
    const t = t1 + (dt * i) / n;
    const x = rx * Math.cos(t), y = ry * Math.sin(t);
    pts.push([cos * x - sin * y + cx, sin * x + cos * y + cy]);
  }
  return pts;
}

/** Chemin (M, A, Q, T, Z absolus — ceux du logo) → liste de points. */
export function flatten(d) {
  const t = tokens(d);
  const pts = [];
  let i = 0, cmd = '', x = 0, y = 0, cpx = 0, cpy = 0;
  const num = () => parseFloat(t[i++]);
  while (i < t.length) {
    if (/[MAQTZ]/i.test(t[i])) cmd = t[i++].toUpperCase();
    if (cmd === 'M') { x = num(); y = num(); pts.push([x, y]); cpx = x; cpy = y; cmd = 'L'; }
    else if (cmd === 'A') {
      const rx = num(), ry = num(), phi = num(), fa = num(), fs = num(), x2 = num(), y2 = num();
      pts.push(...arcPoints(x, y, rx, ry, phi, fa, fs, x2, y2));
      x = x2; y = y2; cpx = x; cpy = y;
    } else if (cmd === 'Q' || cmd === 'T') {
      let qx, qy;
      if (cmd === 'Q') { qx = num(); qy = num(); } else { qx = 2 * x - cpx; qy = 2 * y - cpy; }
      const x2 = num(), y2 = num();
      for (let k = 1; k <= 24; k++) {
        const s = k / 24, u = 1 - s;
        pts.push([u * u * x + 2 * u * s * qx + s * s * x2, u * u * y + 2 * u * s * qy + s * s * y2]);
      }
      cpx = qx; cpy = qy; x = x2; y = y2;
    } else if (cmd === 'Z') { pts.push(pts[0]); cmd = ''; }
    else if (cmd === 'L') { x = num(); y = num(); pts.push([x, y]); }
    else i++;
  }
  return pts;
}

function inside(poly, px, py) {
  // Règle pair-impair (le croissant est un contour simple).
  let c = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i], [xj, yj] = poly[j];
    if ((yi > py) !== (yj > py) && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi) c = !c;
  }
  return c;
}

function nearLine(line, px, py, r2) {
  for (let i = 1; i < line.length; i++) {
    const [ax, ay] = line[i - 1], [bx, by] = line[i];
    const vx = bx - ax, vy = by - ay;
    const l = vx * vx + vy * vy;
    let s = l ? ((px - ax) * vx + (py - ay) * vy) / l : 0;
    s = Math.max(0, Math.min(1, s));
    const qx = ax + s * vx - px, qy = ay + s * vy - py;
    if (qx * qx + qy * qy <= r2) return true;
  }
  return false;
}

/** Rend le logo en RGBA (Uint8Array size×size×4). */
export function renderLogo(size, palette = PALETTES.on) {
  const moon = flatten(MOON_PATH);
  const wave = flatten(WAVE_PATH);
  const [vx, vy, vw] = VIEWBOX;
  const scale = vw / size;
  const SS = 8;
  const out = new Uint8Array(size * size * 4);
  const r2 = 2.5 * 2.5;
  const box = (pts, pad) => [Math.min(...pts.map((q) => q[0])) - pad, Math.min(...pts.map((q) => q[1])) - pad,
    Math.max(...pts.map((q) => q[0])) + pad, Math.max(...pts.map((q) => q[1])) + pad];
  const wb = box(wave, 2.5), mb = box(moon, 0);
  const inBox = (b, x, y) => x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      let m = 0, w = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const x = vx + (px + (sx + 0.5) / SS) * scale;
          const y = vy + (py + (sy + 0.5) / SS) * scale;
          if (inBox(wb, x, y) && nearLine(wave, x, y, r2)) w++;
          else if (inBox(mb, x, y) && inside(moon, x, y)) m++;
        }
      }
      const n = SS * SS;
      // Vague par-dessus la lune (ordre du SVG).
      const aw = (w / n) * (palette.wave[3] / 255);
      const am = (m / n) * (palette.moon[3] / 255);
      const a = aw + am * (1 - aw);
      const o = (py * size + px) * 4;
      if (a > 0) {
        for (let c = 0; c < 3; c++) {
          out[o + c] = Math.round((palette.wave[c] * aw + palette.moon[c] * am * (1 - aw)) / a);
        }
      }
      out[o + 3] = Math.round(a * 255);
    }
  }
  return out;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
}

export function encodePng(rgba, width, height) {
  const raw = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (width * 4 + 1)] = 0;
    Buffer.from(rgba.buffer, rgba.byteOffset + y * width * 4, width * 4).copy(raw, y * (width * 4 + 1) + 1);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; ihdr[9] = 6; ihdr[10] = 0; ihdr[11] = 0; ihdr[12] = 0;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw, { level: 9 })), chunk('IEND', Buffer.alloc(0)),
  ]);
}

/** { 'icons/nyxguard-16.png': Buffer, … , 'icons/nyxguard-off-16.png': … } */
export function iconFiles(sizes = [16, 32, 48, 128]) {
  const out = {};
  for (const s of sizes) {
    out[`icons/nyxguard-${s}.png`] = encodePng(renderLogo(s, PALETTES.on), s, s);
    out[`icons/nyxguard-off-${s}.png`] = encodePng(renderLogo(s, PALETTES.off), s, s);
  }
  return out;
}

export function logoSvg(moon = 'var(--ink)', wave = 'var(--aur)', size = 30) {
  return `<svg width="${size}" height="${size}" viewBox="20 20 70 70" aria-hidden="true"><path d="${MOON_PATH}" fill="${moon}"/><path d="${WAVE_PATH}" fill="none" stroke="${wave}" stroke-width="5" stroke-linecap="round"/></svg>`;
}
