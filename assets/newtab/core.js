/* Nyx — page Nouvel onglet : noyau des fonds animés (« ambiances »).
 *
 * · Registre des thèmes (NyxNT.register) et cycle de vie : un seul thème
 *   actif ; en changer ARRÊTE l'ancien et lui fait rendre toutes ses
 *   ressources (GL, tableaux typés, surface 2D) avant de démarrer le suivant.
 * · Un SEUL contexte WebGL (canvas #fx) partagé par tous les thèmes GL,
 *   perte / restauration du contexte gérées ici.
 * · Palette lue dans les jetons --nyx-* (readArtPalette), relue au
 *   changement de thème WuOS (`nyx-theme`).
 * · Gouverneur de qualité commun (paliers + hystérésis, jamais d'oscillation),
 *   palier initial selon l'appareil.
 * · Routage du pointeur (glisser / toucher / appui long), pause onglet caché,
 *   persistance du choix (localStorage `nyx.theme`).
 *
 * Scripts classiques (pas de modules ES : la page GTK est servie en file://),
 * chargés en `defer` dans l'ordre : core, gl-util, stage3d, theme-*, picker.
 * Voir docs/themes.md.
 */
(function () {
    'use strict';
    const NT = window.NyxNT = {};
    const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
    NT.reduce = reduce;

    // ── Couleurs ─────────────────────────────────────────────────────────
    // Parse une couleur CSS → [r,g,b] floats via le moteur du navigateur (gère hex, rgb, hsl, named…).
    const _cpCtx = document.createElement('canvas').getContext('2d');
    function parseColor(str) {
        _cpCtx.fillStyle = '#000'; _cpCtx.fillStyle = str;
        const m = /^#([0-9a-f]{6})$/i.exec(_cpCtx.fillStyle);
        if (!m) return [0, 0, 0];
        const n = parseInt(m[1], 16);
        return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
    }
    function mixCol(a, b, t) { return [a[0]+(b[0]-a[0])*t, a[1]+(b[1]-a[1])*t, a[2]+(b[2]-a[2])*t]; }

    // ── Palette « dessin » : jetons --nyx-art-* (nyx_core::theme::ArtRoles).
    // Lue UNE fois par thème (jamais par image). Jeton absent (desktop,
    // page brute) → couleurs historiques de la rose : rendu identique.
    // `themed` = palette WuOS (sinon l'aurore et le tissage gardent leurs
    // couleurs propres) ; `light` = thème clair (mélange additif impossible
    // sur fond clair : les moteurs passent en 'source-over').
    const ART_FALLBACK = {
        a: '#ff4fa3', b: '#ffd6ea', mid: '#ff93c7', hi: '#ff84bf', shadow: '#a8366e',
        leaf: '#38f2c0', line: '#1e1e40', glow: '#ffe9a8', bg: '#05070b', bg2: '#05070b', text: '#dde4ff',
    };
    const ART_TOKENS = { a: '--nyx-art-a', b: '--nyx-art-b', mid: '--nyx-art-mid', hi: '--nyx-art-hi',
        shadow: '--nyx-art-shadow', leaf: '--nyx-art-leaf', line: '--nyx-art-line', glow: '--nyx-art-glow',
        bg: '--nyx-bg', bg2: '--nyx-bg2', text: '--nyx-text' };
    function readArtPalette() {
        const cs = getComputedStyle(document.documentElement);
        const art = {
            themed: cs.getPropertyValue('--nyx-themed').trim() === '1',
            light: cs.getPropertyValue('--nyx-light').trim() === '1',
        };
        for (const k in ART_TOKENS) {
            const rgb = parseColor(cs.getPropertyValue(ART_TOKENS[k]).trim() || ART_FALLBACK[k]);
            art[k] = [Math.round(rgb[0] * 255), Math.round(rgb[1] * 255), Math.round(rgb[2] * 255)];
        }
        if (!art.themed) art.light = false;
        return art;
    }
    const mix255 = (a, b, t) => [Math.round(a[0] + (b[0] - a[0]) * t), Math.round(a[1] + (b[1] - a[1]) * t),
        Math.round(a[2] + (b[2] - a[2]) * t)];
    const hex255 = c => '#' + ((1 << 24) | (c[0] << 16) | (c[1] << 8) | c[2]).toString(16).slice(1);
    Object.assign(NT, { parseColor, mixCol, readArtPalette, mix255, hex255 });

    // Mise à jour à chaud (Android : palette WuOS changée, page ouverte) :
    // remplace le bloc de jetons puis prévient les moteurs (`nyx-theme`),
    // qui recalculent leurs styles pré-calculés — rien par image.
    window.nyxApplyTokens = function (css) {
        if (typeof css !== 'string') return false;
        const m = /^\s*<style[^>]*>([\s\S]*)<\/style>\s*$/i.exec(css);
        let el = document.getElementById('nyx-tokens');
        if (!el) { el = document.createElement('style'); el.id = 'nyx-tokens'; document.head.prepend(el); }
        el.textContent = m ? m[1] : css;
        dispatchEvent(new Event('nyx-theme'));
        return true;
    };

    // Palette des nouveaux thèmes : la palette « dessin » + un reflet vif
    // (`spark` : quasi blanc en sombre, encre foncée en clair). Recalculée
    // au changement de thème seulement ; les abonnés (thème actif,
    // vignettes du sélecteur) sont prévenus.
    const WHITE = [255, 255, 255];
    function computePalette() {
        const p = readArtPalette();
        p.spark = p.light ? mix255(p.shadow, p.text, 0.45) : mix255(p.hi, WHITE, 0.55);
        p.css = (c, a) => 'rgba(' + c[0] + ',' + c[1] + ',' + c[2] + ',' + (a === undefined ? 1 : a) + ')';
        return p;
    }
    NT.pal = computePalette();
    const palSubs = [];
    NT.onPalette = fn => { palSubs.push(fn); };
    addEventListener('nyx-theme', () => {
        NT.pal = computePalette();
        for (const fn of palSubs) { try { fn(NT.pal); } catch (e) { console.error('[Nyx][palette]', e); } }
    });

    // ── Pointeur global (normalisé, Y inversé : même convention que le fluide).
    NT.ptr = { x: 0.5, y: 0.5 };
    const track = e => { NT.ptr.x = e.clientX / innerWidth; NT.ptr.y = 1 - e.clientY / innerHeight; };
    addEventListener('pointermove', track, { passive: true });
    addEventListener('pointerdown', track, { passive: true });

    // ── Appareil : palier de qualité initial ────────────────────────────────
    // phone : petit écran (comptes de particules réduits à la construction) ;
    // tier 0 faible / 1 moyen / 2 fort (cœurs, mémoire, pixels à remplir).
    const phone = Math.min(innerWidth, innerHeight) < 600;
    const cores = navigator.hardwareConcurrency || 4, mem = navigator.deviceMemory || 4;
    const dprCap = phone ? 1.5 : 1.75;
    const fill = innerWidth * innerHeight * Math.pow(Math.min(window.devicePixelRatio || 1, dprCap), 2);
    let tier = 2;
    if (cores < 4 || mem < 2) tier = 0;
    else if (cores < 8 || mem < 4 || fill > 3.2e6) tier = 1;
    NT.device = { phone, tier, dprCap };

    // ── Gouverneur : paliers ordonnés du plus beau au plus léger. ───────────
    // Fenêtres de 1,5 s ; trop lent (> 1,4 × budget) → palier suivant ; 4
    // fenêtres rapides d'affilée → palier précédent. Si l'on doit remonter
    // juste après être redescendu, ce palier devient un plancher définitif :
    // la qualité ne fait jamais le yo-yo.
    NT.governor = function (levels, start) {
        const FRAME_MS = 1000 / 60, WINDOW_MS = 1500, FAST_WINDOWS = 4;
        let level = Math.max(0, Math.min(levels.length - 1, start | 0));
        let acc = 0, frames = 0, fast = 0, warm = true, floor = 0, win = 0, lastDown = -99;
        return {
            get level() { return level; },
            get L() { return levels[level]; },
            reset() { acc = 0; frames = 0; fast = 0; warm = true; },
            // dt = intervalle entre deux images rendues ; vrai si le palier change.
            sample(dt) {
                acc += dt; frames++;
                if (acc < WINDOW_MS) return false;
                const avg = acc / frames, budget = FRAME_MS * (levels[level].every || 1);
                acc = 0; frames = 0; win++;
                if (warm) { warm = false; return false; }          // 1re fenêtre = chargement
                if (avg > budget * 1.4 && level < levels.length - 1) {
                    if (win - lastDown <= 3) floor = level + 1;
                    level++; fast = 0; return true;
                }
                if (avg < budget * 1.1) {
                    if (++fast >= FAST_WINDOWS && level > floor) { level--; lastDown = win; fast = 0; return true; }
                } else fast = 0;
                return false;
            },
        };
    };
    // Palier de départ selon l'appareil (0 = le plus beau).
    NT.startLevel = n => (tier === 2 ? 0 : tier === 1 ? Math.min(1, n - 1) : Math.min(3, n - 1));

    // ── Pointeur d'un thème : glisser / toucher / appui long ────────────────
    // h.down(P), h.move(dx, dy, P), h.up(P, tap). P.hold() = appui long
    // immobile (> 300 ms). Renvoie { P, off() } ; off() retire les écouteurs.
    NT.pointer = function (el, h) {
        const P = { down: false, x: 0, y: 0, x0: 0, y0: 0, t0: 0, moved: false, slop: h.slop || 8,
            hold(now) { return P.down && !P.moved && (now || performance.now()) - P.t0 > 300; } };
        const dn = e => {
            try { el.setPointerCapture(e.pointerId); } catch (_) { /* déjà relâché */ }
            P.down = true; P.x = P.x0 = e.clientX; P.y = P.y0 = e.clientY; P.t0 = performance.now(); P.moved = false;
            if (h.down) h.down(P, e);
        };
        const mv = e => {
            if (!P.down) return;
            const dx = e.clientX - P.x, dy = e.clientY - P.y;
            P.x = e.clientX; P.y = e.clientY;
            if (!P.moved && Math.hypot(P.x - P.x0, P.y - P.y0) > P.slop) P.moved = true;
            if (h.move) h.move(dx, dy, P);
        };
        const up = e => {
            if (!P.down) return;
            const tap = !P.moved && performance.now() - P.t0 < 300;
            P.down = false; P.x = e.clientX; P.y = e.clientY;
            if (h.up) h.up(P, tap);
        };
        el.addEventListener('pointerdown', dn);
        el.addEventListener('pointermove', mv);
        el.addEventListener('pointerup', up);
        el.addEventListener('pointercancel', up);
        return { P, off() {
            el.removeEventListener('pointerdown', dn);
            el.removeEventListener('pointermove', mv);
            el.removeEventListener('pointerup', up);
            el.removeEventListener('pointercancel', up);
            P.down = false;
        } };
    };

    // ── Indications à l'écran (aide, statut, étiquette) ─────────────────────
    const $ = id => document.getElementById(id);
    let statusTxt = '', labelTxt = '';
    NT.ui = {
        hint(text) { const el = $('fx-hint'); if (el) { el.textContent = text || ''; el.classList.toggle('on', !!text); } },
        status(s) {
            if (s === statusTxt) return; statusTxt = s;
            const el = $('fx-status'); if (!el) return;
            if (s) el.textContent = s; el.classList.toggle('on', !!s);
        },
        // Étiquette posée au-dessus d'un point de l'écran (px CSS) ; name null = masquée.
        label(name, sub, x, y) {
            const el = $('fx-label'); if (!el) return;
            if (!name) { if (labelTxt) { labelTxt = ''; el.classList.remove('on'); } return; }
            if (name !== labelTxt) { labelTxt = name; el.firstChild.textContent = name; el.lastChild.textContent = sub; el.classList.add('on'); }
            el.style.transform = 'translate(' + (x - el.offsetWidth / 2 | 0) + 'px,' + (y - el.offsetHeight | 0) + 'px)';
        },
    };

    // ── Contexte WebGL unique ────────────────────────────────────────────────
    // Créé à la première demande sur #fx, partagé par le fluide et les scènes
    // 3D. Profondeur pour la 3D ; anticrénelage seulement sur ordinateur
    // puissant (sur téléphone, le MSAA coûte des dizaines de Mo).
    const glCanvas = $('fx');
    NT.glCanvas = glCanvas;
    let gl = null, glTried = false;
    NT.glLost = false;
    NT.gl = function () {
        if (glTried) return gl;
        glTried = true;
        const attrs = { alpha: false, antialias: !phone && tier === 2, depth: true, stencil: false,
            preserveDrawingBuffer: false, powerPreference: 'default' };
        try {
            gl = glCanvas.getContext('webgl', attrs) || glCanvas.getContext('experimental-webgl', attrs);
        } catch (_) { gl = null; }
        if (gl) {
            glCanvas.addEventListener('webglcontextlost', e => {
                e.preventDefault();
                NT.glLost = true;
                if (cur && cur.canvas === 'fx') { try { cur.engine.stop(); } catch (_) { /* contexte perdu */ } }
            });
            glCanvas.addEventListener('webglcontextrestored', () => {
                NT.glLost = false;
                if (cur && cur.canvas === 'fx') { resetGL(); safeStart(cur); }
            });
        }
        return gl;
    };
    // État GL neutre entre deux thèmes (chaque thème pose le sien au démarrage).
    function resetGL() {
        if (!gl || NT.glLost) return;
        gl.disable(gl.BLEND); gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.depthMask(true);
        gl.useProgram(null);
        gl.bindBuffer(gl.ARRAY_BUFFER, null); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, null);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        for (let u = 2; u >= 0; u--) { gl.activeTexture(gl.TEXTURE0 + u); gl.bindTexture(gl.TEXTURE_2D, null); }
        const n = gl.getParameter(gl.MAX_VERTEX_ATTRIBS);
        for (let i = 0; i < n; i++) gl.disableVertexAttribArray(i);
    }

    // ── Registre et cycle de vie ─────────────────────────────────────────────
    // theme = { id, name, canvas, engine: { start(id), stop(), kick() },
    //           hint?, isNew?, needsGL?, thumb?(g, size, pal),
    //           options?: { label, items: [{ id, label }], get(), set(id) } }
    //           (options : pastilles sous la vignette, cf. picker.js)
    // Deux thèmes peuvent partager un moteur (Nébuleuse / Ciel) : passer de
    // l'un à l'autre rappelle start(id) sans arrêt.
    const themes = [], byId = Object.create(null);
    let cur = null;
    const listeners = [];
    NT.register = t => { if (!byId[t.id]) { themes.push(t); byId[t.id] = t; } };
    NT.available = t => !t.needsGL || (!!NT.gl() && !NT.glLost);
    // Ordre du sélecteur : thèmes historiques d'abord, puis les nouveaux.
    const ORDER = ['nebula', 'aurora', 'sky', 'loom', 'rose', 'vortex', 'flux', 'sphere', 'tess', 'geode', 'topo', 'meduses', 'solaire', 'recif'];
    const rank = id => { const i = ORDER.indexOf(id); return i < 0 ? ORDER.length : i; };
    NT.themes = () => themes.filter(NT.available).sort((a, b) => rank(a.id) - rank(b.id));
    NT.current = () => (cur ? cur.id : null);
    NT.onChange = fn => { listeners.push(fn); };
    const FX_CANVASES = ['fx', 'loom-fx', 'aurora-fx', 'rose-fx', 'vortex-fx'];
    function showCanvas(id) {
        for (const c of FX_CANVASES) { const el = $(c); if (el) el.style.display = c === id ? 'block' : 'none'; }
    }
    function safeStart(t) {
        try { t.engine.start(t.id); return true; } catch (e) {
            console.error('[Nyx][thème ' + t.id + ']', e);
            try { t.engine.stop(); } catch (_) { /* déjà arrêté */ }
            return false;
        }
    }
    NT.use = function (id) {
        let next = byId[id];
        if (!next || !NT.available(next)) next = byId.nebula;
        if (!next || next === cur) return cur ? cur.id : null;
        if (cur && cur.engine !== next.engine) {
            try { cur.engine.stop(); } catch (e) { console.error('[Nyx][arrêt ' + cur.id + ']', e); }
            if (cur.canvas === 'fx') resetGL();
        }
        // Le canvas WebGL inutilisé rend sa surface (le contexte reste).
        if (next.canvas !== 'fx' && glCanvas.width) { glCanvas.width = 0; glCanvas.height = 0; }
        showCanvas(next.canvas);
        NT.ui.status(''); NT.ui.label(null);
        cur = next;
        if (!safeStart(next) && next.id !== 'nebula') return NT.use('nebula');
        NT.ui.hint(next.hint || '');
        for (const fn of listeners) fn(next.id);
        return next.id;
    };
    NT.kick = () => { if (cur && !document.hidden) cur.engine.kick(); };

    // Moteurs Canvas-2D d'origine (init/start/stop/kick/dispose) : à l'arrêt,
    // dispose() + surface plein écran rendue au système.
    NT.legacy2D = function (engine, canvasId) {
        return {
            start() { engine.start(); },
            stop() {
                engine.dispose();
                const cv = $(canvasId);
                if (cv) { cv.width = 0; cv.height = 0; }
            },
            kick() { engine.kick(); },
        };
    };

    // ── Persistance du choix ────────────────────────────────────────────────
    const KEY = 'nyx.theme';
    NT.saved = function () { try { return localStorage.getItem(KEY); } catch (_) { return null; } };
    NT.save = function (id) { try { localStorage.setItem(KEY, id); } catch (_) { /* stockage indisponible */ } };

    // Un SEUL visibilitychange : relance le moteur actif (les boucles ne se
    // replanifient pas tant que l'onglet est caché).
    document.addEventListener('visibilitychange', () => { if (!document.hidden) NT.kick(); });

    // Focus auto de la recherche à la souris seulement : sur téléphone, pas
    // de clavier qui surgit à chaque nouvel onglet.
    if (!matchMedia('(pointer: coarse)').matches) {
        document.querySelector('.search input')?.focus();
    }

    // Démarrage : tous les scripts `defer` sont exécutés avant DOMContentLoaded.
    // Sans choix enregistré (première ouverture, ou ambiance jamais validée) :
    // Méduses. Repli Nébuleuse si la scène 3D ne peut pas démarrer (NT.use).
    const DEFAULT_THEME = NT.defaultTheme = 'meduses';
    document.addEventListener('DOMContentLoaded', () => {
        const s = NT.saved();
        NT.use(s && byId[s] ? s : DEFAULT_THEME);
    });
})();
