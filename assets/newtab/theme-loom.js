/* Nyx — Nouvel onglet : thème « Tissage » (Nocturnal Loom, Canvas-2D)
 * Moteur d'origine déplacé tel quel depuis newtab.html (rendu identique) ;
 * seul le branchement au registre (NyxNT.register) est nouveau. */
(function () {
    'use strict';
    const NT = window.NyxNT;
    const { reduce, readArtPalette, mix255, hex255 } = NT;

    // ══════════════════════════════════════════════════════════════════════
    //  THÈME : Nocturnal Loom (Tissage Nocturne)
    //  Réseau de points lents + filaments fins qui apparaissent/dissolvent
    //  selon la proximité, micro-vibration de corde, pulse-constellation au
    //  clic. 100 % Canvas-2D, hashing spatial pour éviter O(n²).
    //
    //  Archi : init → update → render → dispose. RAF + listeners (resize,
    //  pointerdown) annulés au dispose. Buffers réutilisés entre frames,
    //  aucune allocation par frame (sauf strings rgba — inévitables en 2D).
    //
    //  Lecture des entrées : la souris (NT.ptr.x/NT.ptr.y/reduce) vient du scope
    //  parent (mis à jour par le pointermove global déjà installé), donc
    //  pas de listener mouse à dupliquer ici.
    // ══════════════════════════════════════════════════════════════════════
    const LoomEngine = (() => {
        // Constantes faciles à régler — concentrées ici, jamais en dur ailleurs.
        const LOOM = {
            pointCount:          110,    // points max (réduit si petit écran)
            connectionDistance:  132,    // px : seuil de tissage entre points
            mouseInfluenceRadius: 180,   // px : rayon d'influence souris
            lineOpacity:         0.32,   // alpha de base des filaments
            pulseStrength:       1.0,    // amplitude du pulse de clic
            driftSpeed:          0.16,   // vitesse de dérive (norm. 60 fps)
            glowIntensity:       0.65,   // multiplicateur de glow des points
            vibrationAmp:        0.85,   // px : amplitude vibration corde
            vibrationSpeed:      0.0012, // rad/ms : vitesse vibration
            breathPeriod:        8200,   // ms : période de respiration globale
            trailFilamentLife:   620,    // ms : durée filaments trace souris
            pulseLife:           1400,   // ms : durée d'un pulse de clic
        };

        const loomCanvas = document.getElementById('loom-fx');
        if (!loomCanvas) {
            console.warn('[Nyx][loom] #loom-fx absent — engine désactivé');
            return { start() {}, stop() {}, kick() {}, dispose() {}, LOOM };
        }
        const lctx = loomCanvas.getContext('2d');

        // État (alloué UNE fois) ────────────────────────────────────────
        let W = 0, H = 0, dpr = 1;
        let points = null;
        let n = 0;
        let cellSize = LOOM.connectionDistance;
        // Pools fixes pour pulses et trail — pas de push/shift.
        const PULSES = Array.from({length: 6},  () => ({x:0,y:0,age:9999,life:LOOM.pulseLife}));
        const TRAIL  = Array.from({length: 5},  () => ({x:0,y:0,age:9999}));
        let trailHead = 0, trailAccum = 0;
        // Spatial hash partagé entre frames (Map clear plus rapide que recréer).
        const cells = new Map();
        // Buffers du sélecteur top-k réutilisés (pas d'alloc par pulse).
        const _topBuf  = new Int32Array(8);
        const _topDist = new Float32Array(8);
        // 9 voisins (cellule courante + 8 autour) pour le scan de connexions.
        const NEIGH9 = [[-1,-1],[0,-1],[1,-1],[-1,0],[0,0],[1,0],[-1,1],[0,1],[1,1]];

        let raf = 0, running = false, lastT = 0;
        let onResize = null, onDown = null;
        let inited = false, listening = false, still = false;

        // Couleurs (recalculées au changement de thème, jamais par image).
        // Hors WuOS : exactement les valeurs historiques.
        let bgFill = '#06080f', blend = 'lighter';
        let baseR = 110, baseG = 130, baseB = 200, accR = 140, accG = 240, accB = 220;
        let pulseRGBA = 'rgba(180,230,255,', pulseDotRGBA = 'rgba(200,240,255,';
        let trailRGBA = 'rgba(160,210,255,', pointRGBA = 'rgba(210,224,255,';
        const pre = c => 'rgba(' + c[0] + ',' + c[1] + ',' + c[2] + ',';
        function applyArt() {
            const art = readArtPalette();
            if (!art.themed) {
                bgFill = '#06080f'; blend = 'lighter';
                baseR = 110; baseG = 130; baseB = 200; accR = 140; accG = 240; accB = 220;
                pulseRGBA = 'rgba(180,230,255,'; pulseDotRGBA = 'rgba(200,240,255,';
                trailRGBA = 'rgba(160,210,255,'; pointRGBA = 'rgba(210,224,255,';
                return;
            }
            // Fils : `line` rehaussé (un trait de bordure seul serait invisible
            // en mélange additif) ; proximité souris → `a` ; points et
            // constellations : reflets (sombre) ou ombres (clair).
            const ink = art.light ? art.shadow : art.hi;
            const base = mix255(art.line, ink, 0.55);
            baseR = base[0]; baseG = base[1]; baseB = base[2];
            accR = art.a[0]; accG = art.a[1]; accB = art.a[2];
            pulseRGBA = pre(ink); pulseDotRGBA = pre(mix255(ink, art.a, 0.3));
            trailRGBA = pre(mix255(ink, art.a, 0.5)); pointRGBA = pre(ink);
            blend = art.light ? 'source-over' : 'lighter';
            if (W && H) {
                const g = lctx.createLinearGradient(0, 0, 0, H);
                g.addColorStop(0, hex255(art.bg)); g.addColorStop(1, hex255(art.bg2));
                bgFill = g;
            }
        }

        function resize() {
            dpr = Math.min(window.devicePixelRatio || 1, 2);
            W = innerWidth; H = innerHeight;
            loomCanvas.width  = Math.max(2, (W * dpr) | 0);
            loomCanvas.height = Math.max(2, (H * dpr) | 0);
            loomCanvas.style.width  = W + 'px';
            loomCanvas.style.height = H + 'px';
            lctx.setTransform(dpr, 0, 0, dpr, 0, 0);
            applyArt();   // dégradé du fond à la nouvelle hauteur
            seed();
        }

        function seed() {
            // Densité bornée [60..pointCount] selon surface (cap à 17 000 px² / point).
            n = Math.max(60, Math.min(LOOM.pointCount, ((W * H) / 17000) | 0));
            if (!points || points.length < n) {
                points = new Array(n);
                for (let i = 0; i < n; i++) points[i] = { x:0, y:0, vx:0, vy:0, phase:0, seed:0 };
            }
            for (let i = 0; i < n; i++) {
                const p = points[i];
                p.x = Math.random() * W;
                p.y = Math.random() * H;
                const ang = Math.random() * Math.PI * 2;
                const sp  = (0.04 + Math.random() * 0.08) * LOOM.driftSpeed;
                p.vx = Math.cos(ang) * sp;
                p.vy = Math.sin(ang) * sp;
                p.phase = Math.random() * Math.PI * 2;
                p.seed  = Math.random() * 1000;
            }
            cellSize = LOOM.connectionDistance;
        }

        function update(dt, now) {
            // NT.ptr.x/NT.ptr.y sont normalisés [0..1] avec Y inversé (cf. parent).
            const mxPx = NT.ptr.x * innerWidth;
            const myPx = (1 - NT.ptr.y) * innerHeight;

            const dtN = Math.min(dt / 16.667, 2.5); // facteur normalisé 60 fps
            const wob = 0.00018 * now;
            for (let i = 0; i < n; i++) {
                const p = points[i];
                // Champ pseudo-noise (deux sin déphasés) → dérive organique sans bruit lourd.
                const nx = Math.sin(p.seed * 1.7 + wob) * 0.10;
                const ny = Math.cos(p.seed * 1.3 + wob * 1.15) * 0.10;
                p.vx += nx * dtN * 0.06;
                p.vy += ny * dtN * 0.06;

                // Influence souris : poussée radiale très douce (jamais brusque).
                const dx = p.x - mxPx, dy = p.y - myPx;
                const d2 = dx * dx + dy * dy;
                const R  = LOOM.mouseInfluenceRadius;
                if (d2 < R * R && d2 > 0.5) {
                    const d   = Math.sqrt(d2);
                    const t   = 1 - d / R;
                    const k   = t * t * 0.55;
                    const inv = 1 / d;
                    p.vx += dx * inv * k * dtN;
                    p.vy += dy * inv * k * dtN;
                }

                // Amortissement (sinon la vitesse diverge sous l'effet du noise).
                p.vx *= 0.965;
                p.vy *= 0.965;

                p.x += p.vx * dtN;
                p.y += p.vy * dtN;

                // Wrap doux — le vignette CSS atténue déjà les bords.
                if (p.x < -10) p.x = W + 10;
                else if (p.x > W + 10) p.x = -10;
                if (p.y < -10) p.y = H + 10;
                else if (p.y > H + 10) p.y = -10;
            }

            // Trail : nouveau filament tous les 70 ms si mouvement significatif.
            trailAccum += dt;
            if (trailAccum >= 70) {
                const tx = mxPx, ty = myPx;
                const last = TRAIL[(trailHead - 1 + TRAIL.length) % TRAIL.length];
                if (Math.hypot(tx - last.x, ty - last.y) > 8) {
                    trailHead = (trailHead + 1) % TRAIL.length;
                    TRAIL[trailHead].x = tx;
                    TRAIL[trailHead].y = ty;
                    TRAIL[trailHead].age = 0;
                }
                trailAccum = 0;
            }
            for (let i = 0; i < TRAIL.length;  i++) TRAIL[i].age  += dt;
            for (let i = 0; i < PULSES.length; i++) PULSES[i].age += dt;
        }

        function rebuildCells() {
            // Vide les arrays sans les détacher (pour réutilisation Map-side).
            for (const arr of cells.values()) arr.length = 0;
            for (let i = 0; i < n; i++) {
                const p = points[i];
                const cx = (p.x / cellSize) | 0;
                const cy = (p.y / cellSize) | 0;
                const k  = (cx * 73856093) ^ (cy * 19349663);
                let arr = cells.get(k);
                if (!arr) { arr = []; cells.set(k, arr); }
                arr.push(i);
            }
        }

        // Top-k voisins du point (cx,cy) parmi les n points — tri par insertion
        // (k=7, n≤110 : O(n·k) ≈ 770 ops, négligeable même en boucle de pulses).
        function pulseTopBuf(cx, cy, k) {
            for (let i = 0; i < k; i++) { _topBuf[i] = -1; _topDist[i] = 9e9; }
            for (let i = 0; i < n; i++) {
                const p  = points[i];
                const dx = p.x - cx, dy = p.y - cy;
                const d2 = dx * dx + dy * dy;
                if (d2 < _topDist[k - 1]) {
                    let pos = k - 1;
                    while (pos > 0 && _topDist[pos - 1] > d2) {
                        _topDist[pos] = _topDist[pos - 1];
                        _topBuf[pos]  = _topBuf[pos - 1];
                        pos--;
                    }
                    _topDist[pos] = d2;
                    _topBuf[pos]  = i;
                }
            }
            return _topBuf;
        }

        function render(now) {
            // Fond opaque indigo très sombre — pas de trail entre frames.
            lctx.fillStyle = bgFill;
            lctx.fillRect(0, 0, W, H);

            // Respiration globale : multiplicateur d'alpha [0.78..1.18].
            const breath  = 0.5 + 0.5 * Math.sin(now / LOOM.breathPeriod * Math.PI * 2);
            const breathK = 0.78 + breath * 0.40;

            const mxPx = NT.ptr.x * innerWidth;
            const myPx = (1 - NT.ptr.y) * innerHeight;
            const Rm   = LOOM.mouseInfluenceRadius;
            const Rm2  = Rm * Rm;
            const Cd   = LOOM.connectionDistance;
            const Cd2  = Cd * Cd;
            const invCd = 1 / Cd;

            // Palette (applyArt) : indigo froid (base) → cyan-aurora (boost
            // proximité souris) hors WuOS ; rôles dessin du thème sinon.

            // ── Filaments ─────────────────────────────────────────
            lctx.globalCompositeOperation = blend;
            lctx.lineWidth = 0.7;

            for (let i = 0; i < n; i++) {
                const a  = points[i];
                const cx = (a.x / cellSize) | 0;
                const cy = (a.y / cellSize) | 0;
                for (let kk = 0; kk < 9; kk++) {
                    const ncx = cx + NEIGH9[kk][0], ncy = cy + NEIGH9[kk][1];
                    const nk  = (ncx * 73856093) ^ (ncy * 19349663);
                    const arr = cells.get(nk);
                    if (!arr) continue;
                    for (let m = 0; m < arr.length; m++) {
                        const j = arr[m];
                        if (j <= i) continue; // chaque paire traitée une fois
                        const b  = points[j];
                        const dx = b.x - a.x, dy = b.y - a.y;
                        const d2 = dx * dx + dy * dy;
                        if (d2 > Cd2) continue;
                        const d         = Math.sqrt(d2);
                        const distAlpha = 1 - d * invCd;
                        let alpha = distAlpha * LOOM.lineOpacity * breathK;

                        // Boost sur la souris : midpoint du filament.
                        const midX = (a.x + b.x) * 0.5, midY = (a.y + b.y) * 0.5;
                        const ddx  = midX - mxPx,        ddy  = midY - myPx;
                        const dm2  = ddx * ddx + ddy * ddy;
                        let mouseBoost = 0;
                        if (dm2 < Rm2) {
                            mouseBoost = 1 - dm2 / Rm2;
                            alpha += mouseBoost * 0.45;
                        }
                        if (alpha < 0.012) continue;

                        const r  = (baseR + (accR - baseR) * mouseBoost) | 0;
                        const g  = (baseG + (accG - baseG) * mouseBoost) | 0;
                        const bC = (baseB + (accB - baseB) * mouseBoost) | 0;
                        lctx.strokeStyle = 'rgba(' + r + ',' + g + ',' + bC + ',' + alpha.toFixed(3) + ')';

                        // Vibration : déplacement perpendiculaire du midpoint
                        // (sin déphasé par la somme des phases des deux ancres).
                        const phase  = a.phase + b.phase;
                        const wobble = Math.sin(now * LOOM.vibrationSpeed + phase) * LOOM.vibrationAmp;
                        const nx     = -dy / d, ny = dx / d;
                        const cmidX  = midX + nx * wobble;
                        const cmidY  = midY + ny * wobble;

                        lctx.beginPath();
                        lctx.moveTo(a.x, a.y);
                        lctx.quadraticCurveTo(cmidX, cmidY, b.x, b.y);
                        lctx.stroke();
                    }
                }
            }

            // ── Pulses (constellations éphémères au clic) ─────
            for (let pi = 0; pi < PULSES.length; pi++) {
                const P = PULSES[pi];
                if (P.age >= P.life) continue;
                const t    = P.age / P.life;
                const fade = (1 - t) * (1 - t);
                const TOPN = 7;
                const ti   = pulseTopBuf(P.x, P.y, TOPN);
                lctx.lineWidth = 1.0;
                for (let i = 0; i < TOPN; i++) {
                    const A = points[ti[i]];
                    const B = points[ti[(i + 1) % TOPN]];
                    if (!A || !B) continue;
                    const a = fade * 0.55 * LOOM.pulseStrength;
                    lctx.strokeStyle = pulseRGBA + a.toFixed(3) + ')';
                    lctx.beginPath();
                    lctx.moveTo(A.x, A.y);
                    lctx.lineTo(B.x, B.y);
                    lctx.stroke();
                }
                // Particule centrale qui s'élargit et s'estompe.
                const pa = fade * 0.7 * LOOM.pulseStrength;
                lctx.fillStyle = pulseDotRGBA + pa.toFixed(3) + ')';
                lctx.beginPath();
                lctx.arc(P.x, P.y, 2.5 + t * 12, 0, Math.PI * 2);
                lctx.fill();
                lctx.lineWidth = 0.7;
            }

            // ── Trace souris (filament éphémère vers le point le plus proche) ─
            for (let i = 0; i < TRAIL.length; i++) {
                const T = TRAIL[i];
                if (T.age > LOOM.trailFilamentLife) continue;
                const tAge = 1 - T.age / LOOM.trailFilamentLife;
                let best = -1, bd2 = 9e9;
                for (let j = 0; j < n; j++) {
                    const p  = points[j];
                    const dx = p.x - T.x, dy = p.y - T.y;
                    const d2 = dx * dx + dy * dy;
                    if (d2 < bd2) { bd2 = d2; best = j; }
                }
                if (best < 0) continue;
                const bp = points[best];
                const a  = tAge * 0.35;
                lctx.strokeStyle = trailRGBA + a.toFixed(3) + ')';
                lctx.beginPath();
                lctx.moveTo(T.x, T.y);
                lctx.lineTo(bp.x, bp.y);
                lctx.stroke();
            }

            // ── Points ──────────────────────────────────────────
            for (let i = 0; i < n; i++) {
                const p  = points[i];
                const dx = p.x - mxPx, dy = p.y - myPx;
                const d2 = dx * dx + dy * dy;
                let halo = 0;
                if (d2 < Rm2) halo = 1 - d2 / Rm2;

                const baseAlpha = (0.55 + 0.35 * Math.sin(now * 0.0007 + p.phase)) * breathK;
                const r = 0.9 + halo * 1.6;
                const a = Math.min(1, baseAlpha * (0.7 + halo * 0.6) * LOOM.glowIntensity);
                lctx.fillStyle = pointRGBA + a.toFixed(3) + ')';
                lctx.beginPath();
                lctx.arc(p.x, p.y, r, 0, Math.PI * 2);
                lctx.fill();
            }

            lctx.globalCompositeOperation = 'source-over';
        }

        function tick(now) {
            raf = 0;
            if (!running) return;
            if (!lastT) lastT = now;
            const dt = Math.min(64, now - lastT);
            lastT = now;
            update(dt, now);
            rebuildCells();
            render(now);
            if (!document.hidden) raf = requestAnimationFrame(tick);
        }
        // Boucle UNIQUE, idempotente. Onglet caché → rien (visibilitychange global → kick()).
        function schedule() {
            if (raf || !running || document.hidden) return;
            lastT = 0;
            raf = requestAnimationFrame(tick);
        }

        function spawnPulse(px, py) {
            // Choisir le slot le plus vieux (jamais d'interruption d'un pulse vivant).
            let pick = 0, maxAge = -1;
            for (let i = 0; i < PULSES.length; i++) {
                if (PULSES[i].age > maxAge) { maxAge = PULSES[i].age; pick = i; }
            }
            PULSES[pick].x   = px;
            PULSES[pick].y   = py;
            PULSES[pick].age = 0;
            PULSES[pick].life = LOOM.pulseLife;
        }

        function init() {
            if (inited) return;
            onResize = () => { if (running) resize(); };
            onDown   = (e) => { spawnPulse(e.clientX, e.clientY); };
            resize();
            inited = true;
        }

        // Listeners attachés uniquement quand le moteur tourne.
        function listen(on) {
            if (on === listening) return;
            listening = on;
            if (on) { addEventListener('resize', onResize); loomCanvas.addEventListener('pointerdown', onDown); }
            else    { removeEventListener('resize', onResize); loomCanvas.removeEventListener('pointerdown', onDown); }
        }

        function start() {
            init();
            if (running) return;
            running = true;
            lastT = 0;
            // resize manqué pendant l'arrêt : rattrapage ici.
            if (W !== innerWidth || H !== innerHeight) resize();
            if (reduce) {
                // Mode réduit : une image statique, pas de RAF.
                update(16, performance.now());
                rebuildCells();
                render(performance.now());
                running = false;
                still = true;
                return;
            }
            listen(true);
            schedule();
        }

        function stop() {
            running = false;
            still = false;
            if (raf) { cancelAnimationFrame(raf); raf = 0; }
            listen(false);
        }

        function kick() { schedule(); }

        // Thème changé : couleurs recalculées ; image statique redessinée.
        addEventListener('nyx-theme', () => {
            if (!inited) return;
            applyArt();
            if (still) { rebuildCells(); render(performance.now()); }
        });

        function dispose() {
            stop();
            cells.clear();
            inited = false;
        }

        return { init, start, stop, kick, dispose, LOOM };
    })();

    NT.register({ id: 'loom', name: 'Tissage', canvas: 'loom-fx', engine: NT.legacy2D(LoomEngine, 'loom-fx'),
        // Vignette : quelques nœuds reliés par des fils fins.
        thumb(g, s, p) {
            let k = 11; const r = () => (k = k * 16807 % 2147483647) / 2147483647;
            const pts = []; for (let i = 0; i < 16; i++) pts.push([s * (.08 + r() * .84), s * (.08 + r() * .84)]);
            const ink = p.light ? p.shadow : p.themed ? p.hi : [210, 224, 255];
            g.lineWidth = 1;
            for (let i = 0; i < pts.length; i++) for (let j = i + 1; j < pts.length; j++) {
                const d = Math.hypot(pts[i][0] - pts[j][0], pts[i][1] - pts[j][1]);
                if (d < s * .32) { g.strokeStyle = p.css(ink, .5 * (1 - d / (s * .32))); g.beginPath(); g.moveTo(pts[i][0], pts[i][1]); g.lineTo(pts[j][0], pts[j][1]); g.stroke(); }
            }
            g.fillStyle = p.css(ink, .9);
            for (const q of pts) { g.beginPath(); g.arc(q[0], q[1], 1.6, 0, 6.2832); g.fill(); }
        } });
})();
