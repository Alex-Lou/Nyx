/* Nyx — Nouvel onglet : thème « Tourbillon » (Canvas-2D) — galaxie spirale
 * de particules qui s'enroulent vers le centre ; le doigt crée un
 * tourbillon secondaire, l'appui long charge une gerbe lâchée au relâché.
 *
 * Perf : tableaux typés alloués au démarrage (et au redimensionnement),
 * sprites lumineux pré-rendus au changement de palette, aucune allocation
 * par image ; le gouverneur réduit le nombre de particules dessinées.
 * À l'arrêt : boucle coupée, tableaux et sprites relâchés, surface du
 * canvas rendue au système (comme Rose). */
(function () {
    'use strict';
    const NT = window.NyxNT;
    const reduce = NT.reduce;
    const TAU = Math.PI * 2;
    const LEVELS = [{ dens: 1 }, { dens: .8 }, { dens: .65 }, { dens: .5 }, { dens: .4 }, { dens: .3 }];
    const cv = document.getElementById('vortex-fx');

    let ctx = null, W = 0, H = 0, dpr = 1, raf = 0, running = false, lastT = 0, gov = null, ptr = null;
    let N = 0, r, th, w, br, ty, dx, dy, cx = 0, cy = 0, R = 1, form = 0, charge = 0, bgFill = null;
    let SPR = null, light = false, blend = 'lighter';
    let seed = 7;
    const rnd = () => (seed = seed * 16807 % 2147483647) / 2147483647;

    // Sprite lumineux : cœur (blanchi en sombre) + halo.
    function glowSprite(c, size) {
        const s = document.createElement('canvas'); s.width = s.height = size;
        const g = s.getContext('2d'), gr = g.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
        const core = light ? c : NT.mix255(c, [255, 255, 255], .6);
        gr.addColorStop(0, 'rgba(' + core + ',1)'); gr.addColorStop(.18, 'rgba(' + c + ',.55)');
        gr.addColorStop(.5, 'rgba(' + c + ',.12)'); gr.addColorStop(1, 'rgba(' + c + ',0)');
        g.fillStyle = gr; g.fillRect(0, 0, size, size);
        return s;
    }
    function palette() {
        const p = NT.pal;
        light = p.light; blend = light ? 'source-over' : 'lighter';
        // en clair : sprites plus denses (ombre) pour rester visibles sans addition
        const A = light ? NT.mix255(p.a, p.text, .15) : p.a, B = light ? NT.mix255(p.b, p.text, .25) : p.b;
        SPR = { hi: glowSprite(light ? p.shadow : p.hi, 64), ramp: [0, .25, .5, .75, 1].map(t => glowSprite(NT.mix255(A, B, t), 48)) };
        if (ctx && H) {
            const g = ctx.createLinearGradient(0, 0, 0, H);
            g.addColorStop(0, NT.hex255(p.bg)); g.addColorStop(1, NT.hex255(p.bg2)); bgFill = g;
        }
    }
    function spawn(i, first) {
        const arm = i % 3; r[i] = first ? R * (.08 + rnd() * .95) : R * (.85 + rnd() * .2);
        th[i] = arm * TAU / 3 + (rnd() - .5) * (.25 + .35 * rnd()); w[i] = .7 + rnd() * .6; br[i] = .35 + rnd() * .65;
        ty[i] = Math.min(4, (r[i] / R * 5) | 0);
        if (first) {
            if (reduce) { dx[i] = 0; dy[i] = 0; } else { dx[i] = (rnd() - .5) * W * 1.4; dy[i] = (rnd() - .5) * H * 1.4; }
        }
    }
    function resize() {
        dpr = Math.min(window.devicePixelRatio || 1, NT.device.dprCap);
        W = innerWidth; H = innerHeight;
        cv.width = Math.max(2, Math.round(W * dpr)); cv.height = Math.max(2, Math.round(H * dpr));
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        N = Math.round(Math.min(1600, Math.max(700, W * H / 420)));
        r = new Float32Array(N); th = new Float32Array(N); w = new Float32Array(N); br = new Float32Array(N);
        ty = new Uint8Array(N); dx = new Float32Array(N); dy = new Float32Array(N);
        cx = W / 2; cy = W > H ? H * .6 : H * .66; R = Math.min(W, H) * (W > H ? .4 : .46);
        seed = 7;
        for (let i = 0; i < N; i++) spawn(i, true);
        form = reduce ? 1 : 0;
        palette();
    }
    function render(now, dt) {
        const P = ptr.P;
        ctx.globalCompositeOperation = 'source-over'; ctx.globalAlpha = 1;
        ctx.fillStyle = bgFill; ctx.fillRect(0, 0, W, H);
        form = Math.min(1, form + dt / 6000);
        const k = dt / 16.7, decay = Math.pow(P.down ? .985 : .955, k);
        if (P.down && !P.moved) charge = Math.min(1, charge + dt / 1600);
        ctx.globalCompositeOperation = blend;
        const core = R * (.22 + .04 * Math.sin(now * .002));
        ctx.globalAlpha = .55 * form; ctx.drawImage(SPR.hi, cx - core * 2, cy - core * 2, core * 4, core * 4);
        const n = Math.max(200, Math.round(N * gov.L.dens)), base = R * .05;
        const rad = R * (P.moved ? .35 : .55), rad2 = rad * rad, push = P.moved ? 1.6 : 1 + charge * 3;
        for (let i = 0; i < n; i++) {
            const rr = r[i];
            th[i] += (.0016 * (.92 + .16 * w[i]) * k) * Math.pow(R / (rr + R * .08), .55);
            r[i] -= rr * .0006 * k * form;
            if (r[i] < base) { spawn(i, false); continue; }
            const phi = th[i] + 2.4 * Math.log(r[i] / base);
            let x = cx + Math.cos(phi) * r[i], y = cy + Math.sin(phi) * r[i] * .86;
            if (P.down) { // tourbillon secondaire au doigt
                const ex = P.x - (x + dx[i]), ey = P.y - (y + dy[i]), d2 = ex * ex + ey * ey;
                if (d2 < rad2) {
                    const d = Math.sqrt(d2) + 1, f = (1 - d / rad) * push * k;
                    dx[i] += (ex / d * f * 1.4 - ey / d * f * 2.2); dy[i] += (ey / d * f * 1.4 + ex / d * f * 2.2);
                }
            }
            dx[i] *= decay; dy[i] *= decay; x += dx[i]; y += dy[i];
            const s = (2 + br[i] * 5) * (.6 + .4 * Math.sin(now * .003 + i));
            ctx.globalAlpha = br[i] * (.35 + .65 * form);
            ctx.drawImage(SPR.ramp[ty[i]], x - s, y - s, s * 2, s * 2);
        }
        ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over';
    }
    // Relâché : gerbe proportionnelle à la charge.
    function burst(x0, y0) {
        if (charge > .15) {
            const base = R * .05, lim = R * .7;
            for (let i = 0; i < N; i++) {
                const phi = th[i] + 2.4 * Math.log(r[i] / base);
                const x = cx + Math.cos(phi) * r[i] + dx[i], y = cy + Math.sin(phi) * r[i] * .86 + dy[i], ex = x - x0, ey = y - y0, d = Math.hypot(ex, ey) + 1;
                if (d < lim) { const f = charge * 26 * (1 - d / lim); dx[i] += ex / d * f; dy[i] += ey / d * f; }
            }
        }
        charge = 0;
    }
    function tick(now) {
        raf = 0;
        if (!running) return;
        const dt = Math.min(48, lastT ? now - lastT : 16.7);
        gov.sample(lastT ? now - lastT : 16.7);
        lastT = now;
        render(now, dt);
        schedule();
    }
    function schedule() {
        if (raf || !running || document.hidden || reduce) return;
        raf = requestAnimationFrame(tick);
    }
    function still() { render(performance.now(), 0); }
    const onResize = () => { if (!running) return; resize(); if (reduce) still(); };
    NT.onPalette(() => { if (!running) return; palette(); if (reduce) still(); });

    const engine = {
        start() {
            ctx = cv.getContext('2d');
            gov = NT.governor(LEVELS, NT.startLevel(LEVELS.length));
            ptr = NT.pointer(cv, {
                slop: 6,
                down() { charge = 0; if (reduce) still(); },
                move() { if (reduce) still(); },
                up(P) { burst(P.x, P.y); if (reduce) still(); },
            });
            resize();
            running = true; lastT = 0;
            addEventListener('resize', onResize);
            if (reduce) still(); else schedule();
        },
        stop() {
            running = false;
            if (raf) { cancelAnimationFrame(raf); raf = 0; }
            removeEventListener('resize', onResize);
            if (ptr) { ptr.off(); ptr = null; }
            r = th = w = br = ty = dx = dy = null; N = 0;
            SPR = null; bgFill = null; gov = null;
            cv.width = 0; cv.height = 0;   // surface plein écran rendue tout de suite
            ctx = null;
        },
        kick() { if (running && !raf) { lastT = 0; gov.reset(); schedule(); } },
    };

    NT.register({ id: 'vortex', name: 'Tourbillon', canvas: 'vortex-fx', isNew: true, engine,
        hint: 'Touche pour créer un tourbillon · glisse pour entraîner · reste appuyé puis lâche pour une gerbe',
        thumb(g, s, p) {
            for (let i = 0; i < 170; i++) {
                const rr = 3 + i * .24, a = i * .35, c = NT.mix255(p.a, p.b, Math.min(1, rr / 42));
                g.fillStyle = p.css(c, .85);
                g.beginPath(); g.arc(s * .5 + Math.cos(a) * rr, s * .54 + Math.sin(a) * rr * .86, 1.3, 0, TAU); g.fill();
            }
            const gr = g.createRadialGradient(s * .5, s * .54, 0, s * .5, s * .54, s * .16);
            gr.addColorStop(0, p.css(p.light ? p.shadow : p.hi, .9)); gr.addColorStop(1, p.css(p.light ? p.shadow : p.hi, 0));
            g.fillStyle = gr; g.fillRect(0, 0, s, s);
        } });
})();
