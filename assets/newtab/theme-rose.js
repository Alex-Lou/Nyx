/* Nyx — Nouvel onglet : thème « Rose » (néon, Canvas-2D)
 * Moteur d'origine déplacé tel quel depuis newtab.html (rendu identique) ;
 * seul le branchement au registre (NyxNT.register) est nouveau. */
(function () {
    'use strict';
    const NT = window.NyxNT;
    const { reduce, readArtPalette, mix255, hex255 } = NT;

    // ══════════════════ Thème « Rose » — néon élégant ═════════════════════
    // Une rose néon pousse (tige → feuilles → bourgeon) puis éclot, entourée
    // de lucioles douces. Canvas-2D (#rose-fx), même cycle de vie que Aurora.
    // Lueur = 3 traits superposés en mode 'lighter' (pas de shadowBlur, trop
    // coûteux) ; lucioles = sprite pré-rendu. Clic sur la fleur : frisson
    // des pétales et envol de lucioles.
    const RoseEngine = (() => {
        const cv = document.getElementById('rose-fx');
        if (!cv) return { init() {}, start() {}, stop() {}, kick() {}, dispose() {} };
        const ctx = cv.getContext('2d');

        // ── Budget perf (téléphone) ─────────────────────────────────────────
        // · Zéro allocation par image : pas de Path2D, de dégradé ni de chaîne
        //   de couleur créés dans la boucle (tout est pré-calculé au resize).
        // · Densité de pixels plafonnée à 1.5 (les traits néon restent nets).
        // · 60 i/s pendant la pousse et les interactions, 30 i/s au repos.
        // · Arrêt complet onglet caché / thème quitté (listeners retirés).
        const TAU = Math.PI * 2;
        const DPR_MAX = 1.5, IDLE_FRAME_MS = 33, GROW_END_S = 11;
        // Couleurs : rôles dessin du thème (readArtPalette, cf.
        // docs/wuos-dessins.md). Hors WuOS, les jetons valent exactement les
        // couleurs historiques (pétale #FF4FA3, cœur #FFD6EA, tige #38F2C0,
        // luciole #FFE9A8) et le rendu est inchangé.
        let PETAL = [255, 79, 163], PETAL_CORE = [255, 214, 234];
        let STEM = [56, 242, 192], FLY = [255, 233, 168];
        const rgba = (c, a) => 'rgba(' + c[0] + ',' + c[1] + ',' + c[2] + ',' + a + ')';
        const light = c => [Math.min(255, c[0] + 90), Math.min(255, c[1] + 90), Math.min(255, c[2] + 90)];
        // Styles néon pré-calculés : halo / lueur / cœur ; l'intensité passe
        // par globalAlpha (aucune chaîne construite par image). Recalculés
        // seulement au changement de thème (applyArt).
        const neonStyle = (c, core = light(c), k = 1) =>
            ({ halo: rgba(c, 0.07 * k), glow: rgba(c, 0.28 * k), core: rgba(core, 0.95) });
        // S_LAYERS : un style par couronne de pétales (extérieure → cœur).
        let art = null, S_LAYERS = null, S_STEM = null, S_CORE = null, LEAF_FILL = '', BLEND = 'lighter';
        const WHITE3 = [255, 255, 255];
        function applyArt() {
            art = readArtPalette();
            PETAL = art.a; PETAL_CORE = art.b; STEM = art.leaf; FLY = art.glow;
            if (!art.themed) {
                const sp = neonStyle(PETAL);
                S_LAYERS = [sp, sp, sp, sp]; S_STEM = neonStyle(STEM); S_CORE = neonStyle(PETAL_CORE);
                LEAF_FILL = rgba(STEM, 0.06); BLEND = 'lighter';
            } else if (!art.light) {
                // Sombre : néon additif. Couronnes a → mid → b (dégradé du
                // thème), trait clair = reflet (30 % vers le blanc, art-hi pour a).
                const st = c => neonStyle(c, mix255(c, WHITE3, 0.3));
                S_LAYERS = [neonStyle(PETAL, art.hi), st(art.mid), st(PETAL_CORE), st(PETAL_CORE)];
                S_STEM = neonStyle(STEM, mix255(STEM, WHITE3, 0.25));
                S_CORE = neonStyle(art.hi, mix255(art.hi, WHITE3, 0.5));
                LEAF_FILL = rgba(STEM, 0.08); BLEND = 'lighter';
            } else {
                // Clair : peinture ('source-over') ; trait plein foncé (ombre),
                // halos plus marqués, sinon le dessin se dissout dans le fond.
                const st = c => neonStyle(c, mix255(c, art.text, 0.2), 1.6);
                S_LAYERS = [neonStyle(PETAL, art.shadow, 1.6), st(art.mid), st(PETAL_CORE), st(PETAL_CORE)];
                S_STEM = neonStyle(STEM, mix255(STEM, art.text, 0.3), 1.6);
                S_CORE = neonStyle(art.hi, art.shadow, 1.4);
                LEAF_FILL = rgba(STEM, 0.16); BLEND = 'source-over';
            }
        }
        const clamp01 = v => (v < 0 ? 0 : v > 1 ? 1 : v);
        const ease = t => { t = clamp01(t); return t * t * (3 - 2 * t); };
        const easeOut = t => { t = clamp01(t); return 1 - Math.pow(1 - t, 3); };
        const span = (t, a, b) => ease((t - a) / (b - a));

        let W = 0, H = 0, dpr = 1, raf = 0, running = false, inited = false, listening = false, still = false;
        let t0 = 0, last = 0, lastDraw = 0, mxp = -1e4, myp = -1e4, shiver = 0;
        let L = null;                                   // géométrie (resize)
        let flies = [], flySprite = null, haloSprite = null, bg = null, petalFill = null;
        let onResize = null, onMove = null, onLeave = null, onDown = null, onUp = null;
        const pt = { x: 0, y: 0 }, pt2 = { x: 0, y: 0 };  // tampons réutilisés

        // ── Traînée tactile ─────────────────────────────────────────────────
        // Glisser : une luciole tous les TRAIL_STEP px parcourus (indépendant
        // de la fréquence d'écran). Rester appuyé : des lucioles naissent en
        // couronne et tournent autour du doigt. Réserve fixe recyclée en
        // anneau : aucune allocation pendant le geste.
        const TRAIL_MAX = 72, TRAIL_STEP = 9, HOLD_EVERY_MS = 70;
        let trail = [], trailHead = 0, trailAlive = 0;
        let pressed = false, px = 0, py = 0, lastSpawnX = 0, lastSpawnY = 0, holdAcc = 0, holdAng = 0;

        function radialSprite(size, stops) {
            const c = document.createElement('canvas');
            c.width = c.height = size;
            const g = c.getContext('2d');
            const gr = g.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
            for (const [o, col] of stops) gr.addColorStop(o, col);
            g.fillStyle = gr; g.fillRect(0, 0, size, size);
            return c;
        }

        // À droite sur grand écran (centre réservé au logo et à la recherche),
        // centrée sous la recherche sur téléphone.
        function layout() {
            const wide = W >= 900;
            const u = Math.min(W, H) * (wide ? 0.0105 : 0.0095);
            const fx = wide ? W * 0.78 : W * 0.5;
            const fy = wide ? H * 0.40 : H * 0.70;
            L = { u, fx, fy, bx: fx - u * 6, by: H + u * 2 };
        }

        function resize() {
            dpr = Math.min(window.devicePixelRatio || 1, DPR_MAX);
            W = innerWidth; H = innerHeight;
            cv.width = Math.round(W * dpr); cv.height = Math.round(H * dpr);
            ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
            layout();
            buildGradients();
        }

        // Fond et remplissage des pétales (resize ou changement de thème).
        function buildGradients() {
            bg = ctx.createLinearGradient(0, 0, 0, H);
            // Dégradé de remplissage commun à tous les pétales (même centre).
            petalFill = ctx.createRadialGradient(L.fx, L.fy, 0, L.fx, L.fy, L.u * 10);
            if (!art.themed) {
                bg.addColorStop(0, '#07060d'); bg.addColorStop(1, '#05070b');
                petalFill.addColorStop(0, rgba(PETAL_CORE, 0.16));
                petalFill.addColorStop(1, rgba(PETAL, 0.05));
                return;
            }
            bg.addColorStop(0, hex255(art.bg)); bg.addColorStop(1, hex255(art.bg2));
            // Cœur creusé (ombre) → b → mi-chemin → a au bord des pétales.
            const k = art.light ? 2.4 : 1;
            petalFill.addColorStop(0, rgba(art.shadow, 0.22 * k));
            petalFill.addColorStop(0.35, rgba(PETAL_CORE, 0.16 * k));
            petalFill.addColorStop(0.7, rgba(art.mid, 0.1 * k));
            petalFill.addColorStop(1, rgba(PETAL, 0.06 * k));
        }

        // Sprites : luciole (lumière chaude) et halo de la fleur.
        function buildSprites() {
            if (!art.themed) {
                flySprite = radialSprite(64, [[0, 'rgba(255,250,232,1)'], [0.08, 'rgba(255,244,210,0.95)'],
                    [0.22, rgba(FLY, 0.32)], [0.55, rgba(FLY, 0.06)], [1, rgba(FLY, 0)]]);
            } else if (!art.light) {
                flySprite = radialSprite(64, [[0, rgba(mix255(FLY, [255, 255, 255], 0.75), 1)],
                    [0.08, rgba(mix255(FLY, [255, 255, 255], 0.45), 0.95)],
                    [0.22, rgba(FLY, 0.32)], [0.55, rgba(FLY, 0.06)], [1, rgba(FLY, 0)]]);
            } else {
                // Clair : luciole = point coloré net + halo doux (pas de blanc).
                flySprite = radialSprite(64, [[0, rgba(FLY, 1)], [0.1, rgba(FLY, 0.9)],
                    [0.24, rgba(FLY, 0.35)], [0.55, rgba(FLY, 0.08)], [1, rgba(FLY, 0)]]);
            }
            haloSprite = radialSprite(256, [[0, rgba(PETAL, 1)], [1, rgba(PETAL, 0)]]);
        }

        function seedFlies() {
            const n = Math.round(Math.min(38, Math.max(16, W * H / 34000)));
            flies = new Array(n);
            for (let i = 0; i < n; i++) flies[i] = resetFly({}, true);
        }
        // Réinitialise une luciole EN PLACE (pas de nouvel objet par cycle).
        function resetFly(f, anywhere) {
            const near = !anywhere && Math.random() < 0.7;
            f.x = near ? L.fx + (Math.random() - 0.5) * L.u * 30 : Math.random() * W;
            f.y = near ? L.fy + (Math.random() - 0.3) * L.u * 30 : Math.random() * H;
            f.vx = (Math.random() - 0.5) * 0.15; f.vy = -0.05 - Math.random() * 0.12;
            f.ph = Math.random() * TAU; f.sp = 0.6 + Math.random() * 1.4;
            f.r = 0.55 + Math.random() * 0.9; f.life = 0; f.max = 9 + Math.random() * 14;
            return f;
        }

        // Trace le chemin courant en néon : halo large, lueur, cœur clair.
        function neon(st, w, a) {
            if (a <= 0.003) return;
            ctx.globalAlpha = a;
            ctx.strokeStyle = st.halo; ctx.lineWidth = w * 6; ctx.stroke();
            ctx.strokeStyle = st.glow; ctx.lineWidth = w * 2.4; ctx.stroke();
            ctx.strokeStyle = st.core; ctx.lineWidth = w; ctx.stroke();
            ctx.globalAlpha = 1;
        }

        // Point de la tige (Bézier cubique ondulée) écrit dans `out`.
        function stemPoint(s, sway, out) {
            const { bx, by, fx, fy, u } = L;
            const ex = fx, ey = fy + u * 2.2;
            const c1x = bx + u * 9 + sway * 0.4, c1y = by - (by - ey) * 0.35;
            const c2x = ex - u * 7 + sway, c2y = by - (by - ey) * 0.75;
            const m = 1 - s, a = m * m * m, b = 3 * m * m * s, c = 3 * m * s * s, d = s * s * s;
            out.x = a * bx + b * c1x + c * c2x + d * ex;
            out.y = a * by + b * c1y + c * c2y + d * ey;
            return out;
        }

        function drawStem(grow, sway) {
            if (grow <= 0) return;
            const N = 56;
            ctx.beginPath();
            for (let i = 0; i <= N; i++) {
                stemPoint((i / N) * grow, sway, pt);
                i ? ctx.lineTo(pt.x, pt.y) : ctx.moveTo(pt.x, pt.y);
            }
            neon(S_STEM, 1.3, 1);
        }

        // Feuille en amande attachée à la tige en `s`, côté `side`.
        function drawLeaf(s, side, open, sway) {
            if (open <= 0) return;
            stemPoint(s, sway, pt); stemPoint(s + 0.02, sway, pt2);
            const x = pt.x, y = pt.y;
            const ang = Math.atan2(pt2.y - y, pt2.x - x) + side * (0.9 + 0.25 * open);
            const len = L.u * 7 * easeOut(open), wid = len * 0.32;
            const ca = Math.cos(ang), sa = Math.sin(ang);
            const tx = x + len * ca, ty = y + len * sa;
            const ax = len * 0.45 * ca, ay = len * 0.45 * sa, wx = -wid * sa, wy = wid * ca;
            ctx.beginPath();
            ctx.moveTo(x, y);
            ctx.quadraticCurveTo(x + ax + wx, y + ay + wy, tx, ty);
            ctx.quadraticCurveTo(x + ax - wx, y + ay - wy, x, y);
            ctx.globalAlpha = open; ctx.fillStyle = LEAF_FILL; ctx.fill(); ctx.globalAlpha = 1;
            neon(S_STEM, 1, open);
            ctx.beginPath(); ctx.moveTo(x, y); ctx.lineTo(tx, ty);
            neon(S_STEM, 0.5, 0.6 * open);
        }

        // Pétale : base au cœur, bord arrondi (cupule), légère encoche au bout.
        function petal(cx, cy, ang, len, wid, alpha, fill, st) {
            const ca = Math.cos(ang), sa = Math.sin(ang);
            // Repère local (a le long du pétale, b en travers) → écran.
            const X = (a, b) => cx + a * ca - b * sa, Y = (a, b) => cy + a * sa + b * ca;
            ctx.beginPath();
            ctx.moveTo(cx, cy);
            ctx.bezierCurveTo(X(len * 0.15, wid * 1.25), Y(len * 0.15, wid * 1.25),
                X(len * 1.12, wid * 1.05), Y(len * 1.12, wid * 1.05), X(len, 0), Y(len, 0));
            ctx.quadraticCurveTo(X(len * 0.88, 0), Y(len * 0.88, 0), X(len, 0), Y(len, 0));
            ctx.bezierCurveTo(X(len * 1.12, -wid * 1.05), Y(len * 1.12, -wid * 1.05),
                X(len * 0.15, -wid * 1.25), Y(len * 0.15, -wid * 1.25), cx, cy);
            if (fill > 0.003) {
                ctx.globalAlpha = fill; ctx.fillStyle = petalFill; ctx.fill(); ctx.globalAlpha = 1;
            }
            neon(st, 1.1, alpha);
        }

        // Rose : 4 couronnes de pétales larges qui se chevauchent + cœur en spirale.
        const LAYERS = [
            { n: 5, len: 9.8, wid: 5.4, rot: 0, delay: 0.3 },
            { n: 5, len: 7.6, wid: 4.4, rot: Math.PI / 5, delay: 0.18 },
            { n: 4, len: 5.4, wid: 3.4, rot: 0.35, delay: 0.08 },
            { n: 3, len: 3.4, wid: 2.4, rot: 1.1, delay: 0 },
        ];
        function drawBloom(bud, open, breath, now) {
            if (bud <= 0) return;
            const { fx, fy, u } = L, UP = -Math.PI / 2;
            for (let l = 0; l < LAYERS.length; l++) {
                const ly = LAYERS[l], o = easeOut((open - ly.delay) / (1 - ly.delay));
                for (let i = 0; i < ly.n; i++) {
                    const fin = ly.rot + (i * TAU) / ly.n - Math.PI / 2;
                    const budAng = UP + (i - (ly.n - 1) / 2) * (0.7 / ly.n);   // bourgeon serré
                    const ang = budAng + (fin - budAng) * o
                        + Math.sin(now * 0.0007 + i + ly.n) * 0.02 * o
                        + (shiver > 0.01 ? shiver * Math.sin(now * 0.02 + i) * 0.05 : 0);
                    const len = u * ly.len * (0.42 + 0.58 * o) * bud * (1 + breath * 0.03);
                    const wid = u * ly.wid * (0.55 + 0.45 * o) * bud;
                    petal(fx, fy, ang, len, wid, bud, o, S_LAYERS[l]);
                }
            }
            if (open > 0.15) {
                const k = ease((open - 0.15) / 0.85), turns = 3 * k, R = u * 1.9, rot = now * 0.0003;
                ctx.beginPath();
                for (let j = 0; j <= 48; j++) {
                    const f = j / 48, a = f * turns * TAU + rot, r = R * f;
                    const x = fx + Math.cos(a) * r, y = fy + Math.sin(a) * r;
                    j ? ctx.lineTo(x, y) : ctx.moveTo(x, y);
                }
                neon(S_CORE, 1, k);
            }
        }

        // Sépales : trois pointes vertes qui tiennent la corolle.
        function drawSepals(bud, open, sway) {
            if (bud <= 0) return;
            const { fx, fy, u } = L, y = fy + u * 2.2;
            for (let side = -1; side <= 1; side++) {
                const ang = Math.PI * 1.5 + side * (0.55 + 0.5 * open);
                const len = u * (side ? 4.2 : 3) * bud;
                const tx = fx + Math.cos(ang) * len + sway * 0.05, ty = y + Math.sin(ang) * len * 0.6;
                ctx.beginPath();
                ctx.moveTo(fx - u * 0.6, y);
                ctx.quadraticCurveTo((fx + tx) / 2 + side * u, (y + ty) / 2 + u, tx, ty);
                ctx.quadraticCurveTo((fx + tx) / 2, (y + ty) / 2 + u * 1.6, fx + u * 0.6, y);
                neon(S_STEM, 0.8, 0.8 * bud);
            }
        }

        function spawnTrail(x, y, vx, vy, max, orbit) {
            const p = trail[trailHead];
            trailHead = (trailHead + 1) % TRAIL_MAX;
            if (p.life >= p.max) trailAlive++;   // réserve libre → occupée
            p.x = x; p.y = y; p.vx = vx; p.vy = vy; p.life = 0; p.max = max;
            p.r = 0.7 + Math.random() * 0.8; p.ph = Math.random() * TAU; p.orbit = orbit;
        }

        // Pendant l'appui : traînée au fil du déplacement, couronne si immobile.
        function feedTouch(dt) {
            if (!pressed) return;
            const dx = px - lastSpawnX, dy = py - lastSpawnY, d = Math.sqrt(dx * dx + dy * dy);
            if (d >= TRAIL_STEP) {
                const n = Math.min(6, (d / TRAIL_STEP) | 0), ux = dx / d, uy = dy / d;
                for (let i = 1; i <= n; i++) {
                    const k = i / n, j = (Math.random() - 0.5) * L.u * 1.2;
                    spawnTrail(lastSpawnX + dx * k - uy * j, lastSpawnY + dy * k + ux * j,
                        -ux * 0.25 + (Math.random() - 0.5) * 0.3, -uy * 0.25 - 0.15 - Math.random() * 0.2,
                        0.9 + Math.random() * 0.8, 0);
                }
                lastSpawnX = px; lastSpawnY = py; holdAcc = 0;
                return;
            }
            holdAcc += dt;
            while (holdAcc >= HOLD_EVERY_MS) {
                holdAcc -= HOLD_EVERY_MS;
                holdAng += 2.39996;   // angle d'or : couronne régulière
                const R = L.u * (3.6 + Math.random() * 2.4);
                spawnTrail(px + Math.cos(holdAng) * R, py + Math.sin(holdAng) * R, 0, 0, 1.4 + Math.random() * 0.9, R);
            }
        }

        function drawTrail(dt) {
            if (!trailAlive) return;
            const k = dt / 16.7, s = L.u * 1.75, drag = Math.pow(0.96, k), sec = dt / 1000;
            for (let i = 0; i < TRAIL_MAX; i++) {
                const p = trail[i];
                if (p.life >= p.max) continue;
                p.life += sec;
                if (p.life >= p.max) { trailAlive--; continue; }
                if (p.orbit && pressed) {
                    // Rotation lente autour du doigt, en se rapprochant un peu.
                    const ox = p.x - px, oy = p.y - py, a = Math.atan2(oy, ox) + 0.035 * k;
                    const r = Math.max(L.u * 2.4, Math.sqrt(ox * ox + oy * oy) * (1 - 0.003 * k));
                    p.x = px + Math.cos(a) * r; p.y = py + Math.sin(a) * r;
                } else {
                    p.ph += 0.05 * k;
                    p.vx = (p.vx + Math.sin(p.ph) * 0.01 * k) * drag;
                    p.vy = (p.vy - 0.004 * k) * drag;
                    p.x += p.vx * k; p.y += p.vy * k;
                }
                const t = p.life / p.max;
                const a = (t < 0.15 ? t / 0.15 : 1 - (t - 0.15) / 0.85) * (0.7 + 0.3 * Math.sin(p.ph * 3));
                if (a < 0.01) continue;
                ctx.globalAlpha = a;
                const r = s * p.r;
                ctx.drawImage(flySprite, p.x - r, p.y - r, r * 2, r * 2);
            }
            ctx.globalAlpha = 1;
        }

        function drawFlies(dt, glow) {
            const k = dt / 16.7, s = L.u * 1.25, drag = Math.pow(0.985, k);
            for (let i = 0; i < flies.length; i++) {
                const f = flies[i];
                f.life += dt / 1000;
                if (f.life > f.max || f.y < -20 || f.x < -20 || f.x > W + 20) { resetFly(f, false); continue; }
                f.ph += 0.02 * f.sp * k;
                f.vx += Math.sin(f.ph * 0.7) * 0.004 * k;
                f.vy += Math.cos(f.ph * 0.5) * 0.003 * k;
                const dx = mxp - f.x, dy = myp - f.y, d2 = dx * dx + dy * dy;
                const reach = pressed ? 90000 : 40000, pull = pressed ? 0.03 : 0.012;
                if (d2 < reach && d2 > 1) { const inv = pull / Math.sqrt(d2); f.vx += dx * inv * k; f.vy += dy * inv * k; }
                f.vx *= drag; f.vy *= drag;
                f.x += f.vx * k; f.y += f.vy * k;
                const fade = Math.min(1, f.life / 2, (f.max - f.life) / 2);
                const a = clamp01(fade * (0.55 + 0.45 * Math.sin(f.ph * 2.1)) * glow);
                if (a < 0.01) continue;
                ctx.globalAlpha = a;
                const r = s * f.r;
                ctx.drawImage(flySprite, f.x - r, f.y - r, r * 2, r * 2);
            }
            ctx.globalAlpha = 1;
        }

        function render(now, dt) {
            const t = (now - t0) / 1000;
            const grow = span(t, 0.2, 3.4);
            const leaf1 = span(t, 1.8, 3.6), leaf2 = span(t, 2.5, 4.3);
            const bud = span(t, 3.0, 5.0), open = span(t, 5.2, 10.5);
            const breath = 0.5 + 0.5 * Math.sin(now * 0.0011);
            const sway = Math.sin(now * 0.0005) * L.u * 1.6;
            shiver *= Math.pow(0.94, dt / 16.7);

            ctx.globalCompositeOperation = 'source-over';
            ctx.fillStyle = bg; ctx.fillRect(0, 0, W, H);
            // Halo rose : sprite pré-rendu, taille et intensité suivent l'éclosion.
            const hr = L.u * (12 + 16 * open);
            ctx.globalAlpha = 0.05 + 0.16 * open + 0.03 * breath * open;
            ctx.drawImage(haloSprite, L.fx - hr, L.fy - hr, hr * 2, hr * 2);
            ctx.globalAlpha = 1;

            ctx.globalCompositeOperation = BLEND;
            drawStem(grow, sway);
            drawLeaf(0.42, 1, leaf1, sway);
            drawLeaf(0.62, -1, leaf2, sway);
            drawSepals(bud, open, sway);
            drawBloom(bud, open, breath, now);
            drawFlies(dt, 0.35 + 0.65 * Math.max(grow * 0.5, open));
            feedTouch(dt);
            drawTrail(dt);
            ctx.globalCompositeOperation = 'source-over';
        }

        function tick(now) {
            raf = 0;
            if (!running) return;
            if (!t0) t0 = now;
            // Au repos (rose éclose, rien ne bouge vite) : 30 i/s suffisent.
            const calm = (now - t0) / 1000 > GROW_END_S && shiver < 0.02 && !pressed && trailAlive === 0;
            if (!calm || now - lastDraw >= IDLE_FRAME_MS - 1) {
                const dt = Math.min(64, last ? now - last : 16.7);
                last = now; lastDraw = now;
                render(now, dt);
            }
            if (!document.hidden) raf = requestAnimationFrame(tick);
        }
        function schedule() {
            if (raf || !running || document.hidden) return;
            last = 0;
            raf = requestAnimationFrame(tick);
        }
        function init() {
            if (inited) return;
            inited = true;
            applyArt();
            buildSprites();
            ctx.lineCap = 'round'; ctx.lineJoin = 'round';
            trail = new Array(TRAIL_MAX);
            for (let i = 0; i < TRAIL_MAX; i++) trail[i] = { x: 0, y: 0, vx: 0, vy: 0, life: 1, max: 0, r: 1, ph: 0, orbit: 0 };
            resize(); seedFlies();
            onResize = () => { resize(); ctx.lineCap = 'round'; ctx.lineJoin = 'round'; };
            onMove = e => {
                mxp = e.clientX; myp = e.clientY;
                if (pressed) { px = e.clientX; py = e.clientY; }
            };
            onLeave = () => { if (!pressed) mxp = myp = -1e4; };
            onUp = () => {
                pressed = false;
                if (mxp > -1e3 && matchMedia('(pointer: coarse)').matches) mxp = myp = -1e4;   // doigt levé
            };
            onDown = e => {
                pressed = true; px = lastSpawnX = mxp = e.clientX; py = lastSpawnY = myp = e.clientY; holdAcc = 0;
                if (cv.setPointerCapture) { try { cv.setPointerCapture(e.pointerId); } catch (_) { /* déjà relâché */ } }
                schedule();
                const dx = e.clientX - L.fx, dy = e.clientY - L.fy;
                if (dx * dx + dy * dy >= (L.u * 14) * (L.u * 14)) return;
                shiver = 1;
                for (let i = 0; i < 10; i++) {   // envol : on recycle 10 lucioles existantes
                    const f = resetFly(flies[(Math.random() * flies.length) | 0], false);
                    f.x = L.fx + (Math.random() - 0.5) * L.u * 6; f.y = L.fy + (Math.random() - 0.5) * L.u * 6;
                    f.vx = (Math.random() - 0.5) * 0.9; f.vy = -0.4 - Math.random() * 0.6; f.max = 4 + Math.random() * 4;
                }
            };
        }
        function listen(on) {
            if (on === listening) return;
            listening = on;
            const f = on ? 'addEventListener' : 'removeEventListener';
            window[f]('resize', onResize);
            cv[f]('pointermove', onMove);
            cv[f]('pointerleave', onLeave);
            cv[f]('pointerdown', onDown);
            window[f]('pointerup', onUp);
            window[f]('pointercancel', onUp);
        }
        function start() {
            init();
            if (running) return;
            running = true; t0 = 0; last = 0; lastDraw = 0; shiver = 0; pressed = false;
            onResize();   // ré-alloue la surface libérée par stop()
            if (reduce) {   // sans animation : rose déjà éclose, une seule image
                running = false; still = true; const now = performance.now(); t0 = now - GROW_END_S * 1000; render(now, 0); return;
            }
            seedFlies();
            listen(true);
            schedule();
        }
        function stop() {
            running = false;
            still = false;
            if (raf) { cancelAnimationFrame(raf); raf = 0; }
            listen(false);
            pressed = false; trailAlive = 0;
            for (let i = 0; i < trail.length; i++) trail[i].life = trail[i].max;
            // Thème quitté : la surface plein écran (~10-25 Mo sur téléphone)
            // est rendue tout de suite au système.
            cv.width = cv.height = 0;
        }
        function kick() { schedule(); }
        // Thème changé : styles, sprites et dégradés refaits UNE fois (la
        // boucle n'alloue toujours rien) ; image statique redessinée.
        addEventListener('nyx-theme', () => {
            if (!inited) return;
            applyArt(); buildSprites();
            if (W && H && L) buildGradients();
            if (still) render(performance.now(), 0);
            else schedule();
        });
        // Libère les surfaces (le canvas plein écran est le plus gros poste mémoire).
        function dispose() {
            stop(); inited = false;
            flies = []; trail = []; flySprite = haloSprite = bg = petalFill = null;
            cv.width = cv.height = 0;
        }
        return { init, start, stop, kick, dispose };
    })();

    NT.register({ id: 'rose', name: 'Rose', canvas: 'rose-fx', engine: NT.legacy2D(RoseEngine, 'rose-fx'),
        // Vignette : tige, feuille et corolle néon en spirale.
        thumb(g, s, p) {
            g.lineCap = 'round'; g.lineWidth = 1.6;
            g.strokeStyle = p.css(p.leaf, .9);
            g.beginPath(); g.moveTo(s * .5, s * .95); g.quadraticCurveTo(s * .44, s * .7, s * .5, s * .45); g.stroke();
            g.beginPath(); g.moveTo(s * .47, s * .72); g.quadraticCurveTo(s * .3, s * .62, s * .28, s * .7); g.quadraticCurveTo(s * .38, s * .76, s * .47, s * .72); g.stroke();
            for (let i = 0; i < 3; i++) {
                g.strokeStyle = p.css(i ? p.b : p.a, .95); g.beginPath();
                for (let a = 0; a < 6.2832 * 1.3; a += .2) { const r = s * (.05 + .19 * a / 8.2) * (1 - i * .25);
                    const x = s * .5 + Math.cos(a + i) * r, y = s * .36 + Math.sin(a + i) * r * .8; if (a) g.lineTo(x, y); else g.moveTo(x, y); }
                g.stroke();
            }
        } });
})();
