/* Nyx — Nouvel onglet : raccourcis (« Raccourcis »).
 *
 * Données fournies par l'app Android seulement, par l'objet `nyxhome`
 * (addWebMessageListener, réservé à l'origine de cette page) : la liste
 * des raccourcis (nom, adresse, couleur, icône data:), le mode
 * d'affichage, deux ou trois sites récents et, une fois, l'ambiance
 * choisie à la première ouverture. Sans `nyxhome` (desktop) : rien ne
 * s'affiche, la page reste celle d'avant.
 *
 * Modes (Réglages › Raccourcis) :
 * · `discret` (défaut) : bande de verre sous la recherche, six icônes au
 *   plus ; elle s'efface (≈ 18 %) quand on touche ou fait glisser
 *   l'animation et revient doucement 1,2 s après le dernier contact ;
 *   focus dans la recherche → la bande s'efface et le panneau s'ouvre ;
 * · `focus` : panneau seulement, quand la recherche a le focus ;
 * · `off` : rien.
 *
 * Le bloc est en position absolue sous la recherche : le titre et la
 * recherche ne bougent jamais. Coût : transitions d'opacité seulement,
 * aucun travail par image, écouteurs de pointeur passifs.
 */
(function () {
    'use strict';
    const bridge = window.nyxhome;
    const root = document.getElementById('sc');
    if (!bridge || !root) return;
    const strip = document.getElementById('sc-strip');
    const panel = document.getElementById('sc-panel');
    const form = document.querySelector('.search');
    // Champ de recherche visible (les champs cachés kak/kax… de DuckDuckGo le précèdent).
    const input = form && form.querySelector('input[name="q"]');
    const STRIP_MAX = 6, LONG_MS = 500, BACK_MS = 1200;

    let mode = 'off', items = [], recent = [], max = 8, open = false;
    let dimTimer = 0, pressTimer = 0, longFired = false;

    const send = msg => { try { bridge.postMessage(JSON.stringify(msg)); } catch (_) { /* page qui se ferme */ } };

    // ── Rendu (seulement quand les données ou le mode changent) ──────────
    function icon(it, cls) {
        const s = document.createElement('span');
        s.className = cls;
        s.style.setProperty('--c', /^#[0-9a-f]{6}$/i.test(it.c || '') ? it.c : '#c8d6ff');
        if (it.i && it.i.startsWith('data:image/png;base64,')) {
            const img = document.createElement('img');
            img.alt = ''; img.src = it.i; img.decoding = 'async';
            s.appendChild(img);
        } else {
            s.textContent = (Array.from((it.t || '?').trim())[0] || '?').toLocaleUpperCase('fr');
        }
        return s;
    }
    function tile(it, i, withName) {
        const b = document.createElement('button');
        b.type = 'button'; b.className = 'sc-tile'; b.dataset.i = String(i);
        b.setAttribute('aria-label', it.t);
        b.appendChild(icon(it, 'sc-ico'));
        if (withName) { const n = document.createElement('span'); n.className = 'sc-name'; n.textContent = it.t; b.appendChild(n); }
        return b;
    }
    function render() {
        strip.textContent = ''; panel.textContent = '';
        const show = mode === 'discret' || mode === 'focus';
        root.hidden = !show;
        root.dataset.mode = mode;
        if (!show) { setOpen(false); return; }
        items.slice(0, STRIP_MAX).forEach((it, i) => strip.appendChild(tile(it, i, false)));
        strip.hidden = mode !== 'discret' || items.length === 0;

        const grid = document.createElement('div'); grid.className = 'sc-grid';
        items.forEach((it, i) => grid.appendChild(tile(it, i, true)));
        if (items.length < max) {
            const add = document.createElement('button');
            add.type = 'button'; add.className = 'sc-tile sc-add'; add.dataset.add = '1';
            const ic = document.createElement('span'); ic.className = 'sc-ico'; ic.textContent = '+'; add.appendChild(ic);
            const n = document.createElement('span'); n.className = 'sc-name'; n.textContent = 'Ajouter'; add.appendChild(n);
            grid.appendChild(add);
        }
        panel.appendChild(grid);
        if (recent.length) {
            const r = document.createElement('div'); r.className = 'sc-recent';
            const h = document.createElement('span'); h.className = 'sc-recent-h'; h.textContent = 'Récents'; r.appendChild(h);
            recent.forEach((it, i) => {
                const b = document.createElement('button');
                b.type = 'button'; b.className = 'sc-site'; b.dataset.r = String(i);
                b.textContent = it.t;
                r.appendChild(b);
            });
            panel.appendChild(r);
        }
    }

    // ── Panneau : ouvert tant que la recherche a le focus ────────────────
    function setOpen(on) {
        on = on && !root.hidden;
        if (on === open) return;
        open = on;
        root.classList.toggle('open', on);
        panel.setAttribute('aria-hidden', on ? 'false' : 'true');
    }
    if (input) {
        input.addEventListener('focus', () => setOpen(true));
        input.addEventListener('blur', () => setOpen(false));
    }
    if (form) form.addEventListener('pointerdown', () => { if (input && document.activeElement === input) setOpen(true); }, { passive: true });

    // ── Ouvrir, appui long ───────────────────────────────────────────────
    function go(url) { if (/^https?:\/\//i.test(url || '')) location.assign(url); }
    function target(e) { return e.target.closest && e.target.closest('.sc-tile, .sc-site'); }
    root.addEventListener('pointerdown', e => {
        // Garder le focus de la recherche : le panneau ne se ferme pas sous le doigt.
        if (open && panel.contains(e.target)) e.preventDefault();
        const t = target(e);
        longFired = false;
        clearTimeout(pressTimer);
        if (t && t.dataset.i !== undefined) {
            pressTimer = setTimeout(() => { longFired = true; send({ t: 'menu', i: +t.dataset.i }); }, LONG_MS);
        }
    });
    const stopPress = () => clearTimeout(pressTimer);
    root.addEventListener('pointerup', stopPress, { passive: true });
    root.addEventListener('pointercancel', stopPress, { passive: true });
    root.addEventListener('pointerleave', stopPress, { passive: true });
    root.addEventListener('contextmenu', e => e.preventDefault());
    root.addEventListener('click', e => {
        const t = target(e);
        if (!t) return;
        if (longFired) { longFired = false; return; }
        if (t.dataset.add) { send({ t: 'add' }); return; }
        if (t.dataset.r !== undefined) { const r = recent[+t.dataset.r]; if (r) go(r.u); return; }
        const it = items[+t.dataset.i];
        if (it) go(it.u);
    });

    // ── Bande discrète : s'efface quand on touche l'animation ────────────
    const outside = e => !(e.target.closest && e.target.closest('main, .picker, .picker-bubble, .picker-scrim'));
    addEventListener('pointerdown', e => {
        if (mode !== 'discret' || !outside(e)) return;
        clearTimeout(dimTimer);
        root.classList.add('dim');
    }, { passive: true });
    const release = () => {
        if (!root.classList.contains('dim')) return;
        clearTimeout(dimTimer);
        dimTimer = setTimeout(() => root.classList.remove('dim'), BACK_MS);
    };
    addEventListener('pointerup', release, { passive: true });
    addEventListener('pointercancel', release, { passive: true });

    // ── Données de l'app ─────────────────────────────────────────────────
    function apply(d) {
        if (!d || d.t !== 'list') return;
        mode = ['off', 'focus', 'discret'].indexOf(d.mode) >= 0 ? d.mode : 'off';
        items = Array.isArray(d.items) ? d.items.filter(x => x && typeof x.u === 'string') : [];
        recent = Array.isArray(d.recent) ? d.recent.filter(x => x && typeof x.u === 'string').slice(0, 3) : [];
        max = d.max | 0 || 8;
        render();
        if (input && document.activeElement === input) setOpen(true);
        if (typeof d.theme === 'string' && window.NyxNT) { NyxNT.save(d.theme); NyxNT.use(d.theme); }
    }
    bridge.onmessage = e => { try { apply(JSON.parse(e.data)); } catch (_) { /* message illisible */ } };
    window.nyxHome = json => { try { apply(JSON.parse(json)); return 1; } catch (_) { return 0; } };
    send({ t: 'get' });
})();
