/* Nyx — Nouvel onglet : thème « Aurore » (orbes néon, Canvas-2D)
 * Moteur d'origine déplacé tel quel depuis newtab.html (rendu identique) ;
 * seul le branchement au registre (NyxNT.register) est nouveau. */
(function () {
    'use strict';
    const NT = window.NyxNT;
    const { reduce, readArtPalette, mix255, hex255 } = NT;

    // ══════════════════ Aurore : orbes néon remontants + filaments ════════
    // Des orbes de néon montent lentement en diffusant un halo ; quand deux
    // orbes se croisent (proximité), un filament de lumière les relie — il
    // s'allume/s'éteint selon la distance, et s'avive près du curseur.
    // Canvas-2D dédié (#aurora-fx). Même lifecycle que LoomEngine.
    const AuroraEngine = (() => {
        const CFG = {
            orbCount: 64, connectDist: 158, mouseRadius: 210,
            rise: 0.85, sway: 0.5, glow: 1.0, lineOpacity: 0.55, pulseLife: 1300,
        };
        const cv = document.getElementById('aurora-fx');
        if (!cv) return { init() {}, start() {}, stop() {}, kick() {}, dispose() {} };
        const ctx = cv.getContext('2d');

        let W = 0, H = 0, dpr = 1, orbs = null, n = 0;
        let raf = 0, running = false, lastT = 0, mx = -1e4, my = -1e4;
        let onResize = null, onDown = null, onMove = null, onLeave = null, onUp = null;
        let listening = false, inited = false, bgGrad = null, still = false;
        const PULSES = Array.from({ length: 6 }, () => ({ x: 0, y: 0, age: 9999, str: 1 }));
        let pulseAlive = 0;  // nb de pulses vivants (évite les boucles inutiles)
        let charge = null;   // etoile en formation pendant l'appui maintenu

        // Palette pré-parsée UNE fois (readPalette) : RGB, couleurs de filaments
        // (4 niveaux de mélange vers le blanc) et sprites de halo pré-rendus.
        const WHITE = [255, 255, 255];
        const hexRGB = h => { const x = h.trim(); const v = x[0] === '#' ? x.slice(1) : x;
            const k = v.length === 3 ? v.split('').map(c => c + c).join('') : v;
            const num = parseInt(k, 16) || 0; return [(num >> 16) & 255, (num >> 8) & 255, num & 255]; };
        const mixA = (A, B, t) => [A[0] + (B[0] - A[0]) * t, A[1] + (B[1] - A[1]) * t, A[2] + (B[2] - A[2]) * t];
        const rgbaA = (A, al) => 'rgba(' + (A[0] | 0) + ',' + (A[1] | 0) + ',' + (A[2] | 0) + ',' + al + ')';
        const rgbS = A => 'rgb(' + (A[0] | 0) + ',' + (A[1] | 0) + ',' + (A[2] | 0) + ')';
        const LV = [0, 0.25, 0.5, 0.75];
        let palRGB = [[74, 242, 200], [70, 214, 160], [138, 123, 255], [157, 110, 247], [123, 224, 255]];
        let palFil = [], sprites = [];
        // Rôles du thème (readPalette) — hors WuOS : valeurs historiques.
        let art = null, TOWARD = WHITE, blend = 'lighter', coreFill = '#ffffff';
        let starLine = '#dffaff', ringLine = '#eafcff', starHot = 'rgba(255,255,255,0.98)', sparkHot = 'rgba(234,252,255,0.9)';
        const clamp01 = v => (v < 0 ? 0 : v > 1 ? 1 : v);

        function buildSprite(c) {
            const S = 128, cvs = document.createElement('canvas');
            cvs.width = cvs.height = S;
            const g = cvs.getContext('2d');
            const gr = g.createRadialGradient(S / 2, S / 2, 0, S / 2, S / 2, S / 2);
            gr.addColorStop(0, rgbaA(c, 1));
            gr.addColorStop(0.28, rgbaA(c, 0.26));
            gr.addColorStop(1, rgbaA(c, 0));
            g.fillStyle = gr; g.fillRect(0, 0, S, S);
            return cvs;
        }
        function readPalette() {
            art = readArtPalette();
            if (art.themed) {
                // Orbes et filaments : rôles dessin (dégradé a → mid → b, feuille, reflet).
                palRGB = [art.a, art.mid, art.b, art.leaf, art.hi];
                // Clair : les éclats tirent vers l'ombre (le blanc s'y perdrait).
                const ink = art.light ? art.shadow : art.hi;
                TOWARD = art.light ? art.shadow : WHITE;
                blend = art.light ? 'source-over' : 'lighter';
                coreFill = art.light ? hex255(art.shadow) : '#ffffff';
                starLine = ringLine = hex255(art.light ? ink : mix255(ink, WHITE, 0.6));
                starHot = rgbaA(art.light ? ink : WHITE, 0.98);
                sparkHot = rgbaA(art.light ? ink : mix255(ink, WHITE, 0.7), 0.9);
            } else {
                const cs = getComputedStyle(document.documentElement);
                const a = hexRGB((cs.getPropertyValue('--nyx-aurora').trim()) || '#4af2c8');
                const nb = hexRGB((cs.getPropertyValue('--nyx-nebula').trim()) || '#9d6ef7');
                const st = hexRGB((cs.getPropertyValue('--nyx-star').trim()) || '#c8d6ff');
                palRGB = [a, mixA(a, st, 0.4), nb, mixA(nb, a, 0.5), mixA(a, hexRGB('#7be0ff'), 0.5)];
                TOWARD = WHITE; blend = 'lighter'; coreFill = '#ffffff';
                starLine = '#dffaff'; ringLine = '#eafcff';
                starHot = 'rgba(255,255,255,0.98)'; sparkHot = 'rgba(234,252,255,0.9)';
            }
            palFil = palRGB.map(c => LV.map(t => rgbS(mixA(c, TOWARD, t))));
            sprites = palRGB.map(buildSprite);
        }
        function buildBg() {
            bgGrad = ctx.createLinearGradient(0, 0, 0, H);
            if (art && art.themed) { bgGrad.addColorStop(0, hex255(art.bg)); bgGrad.addColorStop(1, hex255(art.bg2)); }
            else { bgGrad.addColorStop(0, '#070a14'); bgGrad.addColorStop(1, '#05070b'); }
        }
        // Respawn EN PLACE (aucune allocation).
        function resetOrb(o, spread) {
            o.x = Math.random() * W; o.y = spread ? Math.random() * H : H + Math.random() * 60;
            o.r = 2.0 + Math.random() * 3.4; o.sway = Math.random() * 6.28;
            o.swaySp = 0.4 + Math.random() * 0.9; o.rise = 0.55 + Math.random() * 0.95;
            o.hue = (Math.random() * palRGB.length) | 0; o.tw = Math.random() * 6.28;
            o.tws = 1.5 + Math.random() * 2.2; o.born = 0;
            return o;
        }
        function resize() {
            dpr = Math.min(window.devicePixelRatio || 1, 2);
            W = innerWidth; H = innerHeight;
            cv.width = Math.max(2, (W * dpr) | 0); cv.height = Math.max(2, (H * dpr) | 0);
            cv.style.width = W + 'px'; cv.style.height = H + 'px';
            ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
            buildBg();
            seed();
        }
        function seed() {
            n = Math.max(34, Math.min(CFG.orbCount, ((W * H) / 26000) | 0));
            if (!orbs || orbs.length !== n) {
                orbs = new Array(n);
                for (let i = 0; i < n; i++) orbs[i] = {};
            }
            for (let i = 0; i < n; i++) resetOrb(orbs[i], true);
        }
        const PLIFE = 1150, PSPEED = 0.72;   // onde de clic : durée (ms) + vitesse (px/ms)
        function update(dt, now) {
            const k = Math.min(2.4, dt / 16.67);
            // Etoile en formation : grossit tant qu'on maintient, aspire les voisins.
            if (charge && mx > -1e4) { charge.lx = mx; charge.ly = my; }
            if (charge) {
                charge.r = Math.min(64, (now - charge.t0) * 0.05);
                const pull = charge.r / 64, AR = 200 + charge.r * 3;
                for (let i = 0; i < n; i++) {
                    const o = orbs[i];
                    const dx = charge.lx - o.x, dy = charge.ly - o.y, d2 = dx * dx + dy * dy;
                    if (d2 < AR * AR && d2 > 4) { const d = Math.sqrt(d2), f = pull * (1 - d / AR) * 2.4 * k; o.x += dx / d * f; o.y += dy / d * f; }
                }
            }
            const R = CFG.mouseRadius;
            for (let i = 0; i < n; i++) {
                const o = orbs[i];
                o.y -= o.rise * CFG.rise * k;
                o.sway += o.swaySp * 0.012 * k;
                o.x += Math.sin(o.sway) * CFG.sway * k;
                o.born *= Math.pow(0.95, k);
                const dx = o.x - mx, dy = o.y - my, d2 = dx * dx + dy * dy;
                if (!charge && d2 < R * R && d2 > 1) { const d = Math.sqrt(d2), f = (1 - d / R) * 1.7 * k; o.x += dx / d * f; o.y += dy / d * f; }
                if (pulseAlive) for (let q = 0; q < PULSES.length; q++) {
                    const p = PULSES[q];
                    if (p.age >= PLIFE) continue;
                    const px = o.x - p.x, py = o.y - p.y, pd = Math.sqrt(px * px + py * py) || 1;
                    const ring = p.age * PSPEED, near = Math.abs(pd - ring);
                    if (near < 64) { const f = (1 - p.age / PLIFE) * (1 - near / 64) * 3.2 * p.str * k; o.x += px / pd * f; o.y += py / pd * f; }
                }
                if (o.y < -50) resetOrb(o, false);
                if (o.x < -50) o.x = W + 50; else if (o.x > W + 50) o.x = -50;
            }
            pulseAlive = 0;
            for (let q = 0; q < PULSES.length; q++) { const p = PULSES[q]; p.age += dt; if (p.age < PLIFE) pulseAlive++; }
        }
        // Top-7 préalloué (insertion) pour l'étoile en formation.
        const TOPK = 7, topO = new Int32Array(TOPK), topD = new Float32Array(TOPK);
        function render(now) {
            ctx.globalAlpha = 1;
            ctx.fillStyle = bgGrad; ctx.fillRect(0, 0, W, H);
            ctx.globalCompositeOperation = blend;
            const CD = CFG.connectDist, CD2 = CD * CD, R = CFG.mouseRadius;
            // Filaments : proximité + ONDE DE LUMIERE des clics qui parcourt le
            // réseau (chaque filament traversé par le front s'illumine en blanc).
            for (let i = 0; i < n; i++) {
                const a = orbs[i];
                for (let j = i + 1; j < n; j++) {
                    const b = orbs[j];
                    const dx = a.x - b.x;
                    if (dx > CD || dx < -CD) continue;
                    const dy = a.y - b.y, d2 = dx * dx + dy * dy;
                    if (d2 >= CD2) continue;
                    const d = Math.sqrt(d2), al = 1 - d / CD;
                    const midx = (a.x + b.x) * 0.5, midy = (a.y + b.y) * 0.5;
                    const mdx = midx - mx, mdy = midy - my;
                    const near = Math.max(0, 1 - Math.sqrt(mdx * mdx + mdy * mdy) / R);
                    let wave = 0;
                    if (pulseAlive) for (let q = 0; q < PULSES.length; q++) {
                        const p = PULSES[q];
                        if (p.age >= PLIFE) continue;
                        const pdx = midx - p.x, pdy = midy - p.y;
                        const ring = p.age * PSPEED, dr = Math.abs(Math.sqrt(pdx * pdx + pdy * pdy) - ring);
                        if (dr < 80) wave += (1 - dr / 80) * (1 - p.age / PLIFE) * p.str * 1.35;
                    }
                    wave = Math.min(1.5, wave);
                    const bright = al * al * CFG.lineOpacity * (0.55 + near) + wave * 0.9 * al;
                    ctx.strokeStyle = palFil[a.hue][wave > 0.05 ? Math.round(Math.min(0.75, wave) * 4) : 0];
                    ctx.globalAlpha = clamp01(bright);
                    ctx.lineWidth = 0.6 + al * 1.3 + wave * 1.7;
                    ctx.beginPath(); ctx.moveTo(a.x, a.y); ctx.lineTo(b.x, b.y); ctx.stroke();
                }
            }
            // Orbes (boost 'born' à la naissance) : halo (sprite pré-rendu) + coeur.
            ctx.fillStyle = coreFill;
            for (let i = 0; i < n; i++) {
                const o = orbs[i];
                const tw = 0.6 + 0.4 * Math.sin(o.tw + now * 0.001 * o.tws);
                const bb = 1 + o.born * 1.7;
                const rad = o.r * (3.4 + tw * 1.3) * CFG.glow * bb, R3 = rad * 3.6;
                ctx.globalAlpha = Math.min(1, 0.85 * tw * bb);
                ctx.drawImage(sprites[o.hue], o.x - R3, o.y - R3, R3 * 2, R3 * 2);
                ctx.globalAlpha = Math.min(1, 0.5 * tw * bb);
                ctx.beginPath(); ctx.arc(o.x, o.y, o.r * 0.55 * bb, 0, 6.2832); ctx.fill();
            }
            // Etoile en formation (appui maintenu) : coeur éclatant + filaments
            // tissés vers les 7 orbes proches, intensité croissante avec la charge.
            if (charge) {
                const cx = charge.lx, cy = charge.ly, cr = charge.r, p01 = cr / 64;
                for (let t = 0; t < TOPK; t++) { topO[t] = -1; topD[t] = 1e18; }
                for (let i = 0; i < n; i++) {
                    const dx = orbs[i].x - cx, dy = orbs[i].y - cy, d2 = dx * dx + dy * dy;
                    if (d2 < topD[TOPK - 1]) {
                        let pos = TOPK - 1;
                        while (pos > 0 && topD[pos - 1] > d2) { topD[pos] = topD[pos - 1]; topO[pos] = topO[pos - 1]; pos--; }
                        topD[pos] = d2; topO[pos] = i;
                    }
                }
                ctx.strokeStyle = starLine;
                for (let t = 0; t < TOPK; t++) {
                    if (topO[t] < 0) break;
                    const d = Math.sqrt(topD[t]);
                    if (d > 270) continue;
                    ctx.globalAlpha = clamp01((0.22 + p01 * 0.62) * (1 - d / 270));
                    ctx.lineWidth = 0.8 + p01 * 1.7;
                    ctx.beginPath(); ctx.moveTo(cx, cy); ctx.lineTo(orbs[topO[t]].x, orbs[topO[t]].y); ctx.stroke();
                }
                ctx.globalAlpha = 1;
                const puls = 0.82 + 0.18 * Math.sin(now * 0.012);
                const R2 = (12 + cr) * puls;
                const grd = ctx.createRadialGradient(cx, cy, 0, cx, cy, R2 * 2.6);
                grd.addColorStop(0, starHot);
                grd.addColorStop(0.22, rgbaA(mixA(palRGB[2], TOWARD, 0.45), 0.7));
                grd.addColorStop(1, rgbaA(palRGB[2], 0));
                ctx.fillStyle = grd;
                ctx.beginPath(); ctx.arc(cx, cy, R2 * 2.6, 0, 6.2832); ctx.fill();
                // Sparks en orbite : nombre et rayon croissent avec la charge.
                const ns = 3 + (p01 * 4 | 0), orad = 14 + cr * 0.9;
                const spC0 = sparkHot, spC1 = rgbaA(palRGB[0], 0);
                for (let k = 0; k < ns; k++) {
                    const ang = now * 0.004 + k * (6.2832 / ns);
                    const sxp = cx + Math.cos(ang) * orad, syp = cy + Math.sin(ang) * orad;
                    const sg = ctx.createRadialGradient(sxp, syp, 0, sxp, syp, 7);
                    sg.addColorStop(0, spC0); sg.addColorStop(1, spC1);
                    ctx.fillStyle = sg; ctx.beginPath(); ctx.arc(sxp, syp, 7, 0, 6.2832); ctx.fill();
                }
            }
            // Flash des ondes de clic : double anneau lumineux qui s'étend.
            if (pulseAlive) for (let q = 0; q < PULSES.length; q++) {
                const p = PULSES[q];
                if (p.age >= PLIFE) continue;
                const ring = p.age * PSPEED, a = 1 - p.age / PLIFE, st = Math.min(1.4, p.str);
                ctx.strokeStyle = ringLine;
                ctx.globalAlpha = clamp01(a * a * 0.6 * st);
                ctx.lineWidth = 1.4 + p.str * 2.0;
                ctx.beginPath(); ctx.arc(p.x, p.y, ring, 0, 6.2832); ctx.stroke();
                if (ring > 26) {
                    ctx.strokeStyle = palFil[0][2];
                    ctx.globalAlpha = clamp01(a * a * 0.3 * st);
                    ctx.lineWidth = 0.8 + p.str;
                    ctx.beginPath(); ctx.arc(p.x, p.y, ring - 22, 0, 6.2832); ctx.stroke();
                }
            }
            ctx.globalAlpha = 1;
            ctx.globalCompositeOperation = 'source-over';
        }
        function tick(now) {
            raf = 0;
            if (!running) return;
            if (!lastT) lastT = now;
            const dt = Math.min(60, now - lastT); lastT = now;
            update(dt || 16, now); render(now);
            if (!document.hidden) raf = requestAnimationFrame(tick);
        }
        // Planifie la boucle UNIQUE (idempotent). Onglet caché → rien (le
        // visibilitychange global rappelle kick()).
        function schedule() {
            if (raf || !running || document.hidden) return;
            lastT = 0;
            raf = requestAnimationFrame(tick);
        }
        function spawnPulse(cx, cy, str) {
            let pick = 0, max = -1;
            for (let i = 0; i < PULSES.length; i++) if (PULSES[i].age > max) { max = PULSES[i].age; pick = i; }
            PULSES[pick].x = cx; PULSES[pick].y = cy; PULSES[pick].age = 0; PULSES[pick].str = str;
            pulseAlive = 0;
            for (let q = 0; q < PULSES.length; q++) if (PULSES[q].age < PLIFE) pulseAlive++;
        }
        function init() {
            if (inited) return;
            readPalette();
            onResize = () => { if (running) resize(); };
            onMove = (e) => { mx = e.clientX; my = e.clientY; };
            onLeave = () => { mx = my = -1e4; };
            // Appui = une étoile commence à se former au curseur (charge).
            onDown = (e) => { mx = e.clientX; my = e.clientY; charge = { t0: performance.now(), r: 0, lx: e.clientX, ly: e.clientY }; };
            // Relâcher = naissance de l'orbe (taille ∝ durée) + onde de lumière
            // dans le réseau (force ∝ durée). Tap court = étincelle ; appui
            // long = grosse étoile + onde puissante. pointerup global : marche
            // même si le curseur a quitté le canvas pendant l'appui.
            onUp = () => {
                if (!charge) return;
                const cx = charge.lx, cy = charge.ly, cr = charge.r;
                let hi = 0; for (let i = 1; i < n; i++) if (orbs[i].y < orbs[hi].y) hi = i;
                const nb = resetOrb(orbs[hi], false);
                nb.x = cx; nb.y = cy; nb.r = 2.6 + Math.min(9, cr * 0.13);
                nb.born = 1; nb.rise = 0.5 + Math.random() * 0.6;
                spawnPulse(cx, cy, 0.45 + Math.min(1.7, cr / 28));
                charge = null;
            };
            resize();
            inited = true;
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
        }
        function start() {
            init();
            if (running) return;
            running = true; lastT = 0;
            // resize ignoré pendant l'arrêt (listener retiré) : on rattrape ici.
            if (W !== innerWidth || H !== innerHeight) resize();
            if (reduce) { update(16, performance.now()); render(performance.now()); running = false; still = true; return; }
            listen(true);
            schedule();
        }
        function stop() {
            running = false;
            still = false;
            if (raf) { cancelAnimationFrame(raf); raf = 0; }
            listen(false);
            charge = null;
        }
        function kick() { schedule(); }
        // Thème changé : palette, sprites et fond refaits (une fois), puis
        // l'image statique éventuelle est redessinée.
        addEventListener('nyx-theme', () => {
            if (!inited) return;
            readPalette(); buildBg();
            if (still) render(performance.now());
        });
        function dispose() { stop(); inited = false; }
        return { init, start, stop, kick, dispose, CFG };
    })();

    NT.register({ id: 'aurora', name: 'Aurore', canvas: 'aurora-fx', engine: NT.legacy2D(AuroraEngine, 'aurora-fx'),
        // Vignette : orbes lumineux qui montent, reliés par un filament.
        thumb(g, s, p) {
            const orbs = [[.3, .7, .16, p.a], [.62, .48, .12, p.b], [.45, .28, .09, p.mid], [.75, .8, .1, p.a]];
            g.strokeStyle = p.css(p.light ? p.shadow : p.hi, .45); g.lineWidth = 1;
            g.beginPath(); g.moveTo(orbs[0][0] * s, orbs[0][1] * s); g.lineTo(orbs[1][0] * s, orbs[1][1] * s); g.lineTo(orbs[2][0] * s, orbs[2][1] * s); g.stroke();
            for (const [x, y, r, c] of orbs) {
                const gr = g.createRadialGradient(x * s, y * s, 0, x * s, y * s, r * s);
                gr.addColorStop(0, p.css(c, .95)); gr.addColorStop(.3, p.css(c, .45)); gr.addColorStop(1, p.css(c, 0));
                g.fillStyle = gr; g.fillRect(0, 0, s, s);
            }
        } });
})();
