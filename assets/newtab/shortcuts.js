/* Nyx — Nouvel onglet : raccourcis (« Raccourcis »).
 *
 * Données fournies par l'app seulement : la liste des raccourcis (nom,
 * adresse, couleur, icône data:), le mode d'affichage, deux ou trois
 * sites récents et, une fois (Android), l'ambiance choisie à la première
 * ouverture.
 * · Android : objet `nyxhome` (addWebMessageListener, réservé à l'origine
 *   de cette page) ; appui long et « + Ajouter » ouvrent les dialogues
 *   natifs.
 * · Windows : canal natif de l'onglet (`chrome.webview`, messages
 *   `{nyx:"home",…}` revalidés par Nyx : page Nouvel onglet seulement) ;
 *   réponse par `window.nyxHome`. Clic droit (ou appui long) sur un
 *   raccourci : petit menu de verre Renommer / Déplacer / Retirer ;
 *   « + Ajouter » : adresse et nom saisis ici, vérifiés par Nyx.
 * Sans l'un ou l'autre (desktop GTK) : rien ne s'affiche.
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
    const wv = !bridge && location.origin === 'https://nyx.localhost' && window.chrome && window.chrome.webview;
    const win = Boolean(wv);
    const root = document.getElementById('sc');
    if ((!bridge && !wv) || !root) return;
    const strip = document.getElementById('sc-strip');
    const panel = document.getElementById('sc-panel');
    const form = document.querySelector('.search');
    // Champ de recherche visible (les champs cachés kak/kax… de DuckDuckGo le précèdent).
    const input = form && form.querySelector('input[name="q"]');
    const STRIP_MAX = 6, LONG_MS = 500, BACK_MS = 1200;

    let mode = 'off', items = [], recent = [], max = 8, open = false;
    let dimTimer = 0, pressTimer = 0, longFired = false;

    const send = msg => {
        try {
            if (bridge) bridge.postMessage(JSON.stringify(msg));
            else wv.postMessage(JSON.stringify(Object.assign({ nyx: 'home' }, msg)));
        } catch (_) { /* page qui se ferme */ }
    };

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
        if (t && t.dataset.i !== undefined && e.button === 0) {
            pressTimer = setTimeout(() => { longFired = true; itemMenu(+t.dataset.i, t); }, LONG_MS);
        }
    });
    const stopPress = () => clearTimeout(pressTimer);
    root.addEventListener('pointerup', stopPress, { passive: true });
    root.addEventListener('pointercancel', stopPress, { passive: true });
    root.addEventListener('pointerleave', stopPress, { passive: true });
    root.addEventListener('contextmenu', e => {
        e.preventDefault();
        const t = target(e);
        if (win && t && t.dataset.i !== undefined) itemMenu(+t.dataset.i, t, e.clientX, e.clientY);
    });
    root.addEventListener('click', e => {
        const t = target(e);
        if (!t) return;
        if (longFired) { longFired = false; return; }
        if (t.dataset.add) { if (win) addDialog(); else send({ t: 'add' }); return; }
        if (t.dataset.r !== undefined) { const r = recent[+t.dataset.r]; if (r) go(r.u); return; }
        const it = items[+t.dataset.i];
        if (it) go(it.u);
    });

    // ── Windows : menu d'un raccourci et petits dialogues de verre ───────
    // (Android : dialogues natifs.) Tout est vérifié de nouveau par Nyx.
    let pop = null;
    function closePop() {
        if (!pop) return;
        const p = pop; pop = null;
        p.remove();
        document.removeEventListener('keydown', popKey, true);
        document.removeEventListener('pointerdown', popOutside, true);
    }
    function popKey(e) { if (e.key === 'Escape') { e.preventDefault(); closePop(); } }
    function popOutside(e) { if (pop && !pop.contains(e.target)) closePop(); }
    function showPop(el) {
        closePop();
        pop = el;
        document.body.appendChild(el);
        document.addEventListener('keydown', popKey, true);
        document.addEventListener('pointerdown', popOutside, true);
    }
    function menuAt(entries, anchor, x, y) {
        const m = document.createElement('div');
        m.className = 'sc-menu'; m.setAttribute('role', 'menu');
        entries.forEach(([label, act, cls]) => {
            const b = document.createElement('button');
            b.type = 'button'; b.className = 'sc-menu-item' + (cls ? ' ' + cls : ''); b.textContent = label;
            b.setAttribute('role', 'menuitem');
            b.addEventListener('click', () => { closePop(); act(); });
            m.appendChild(b);
        });
        showPop(m);
        const r = anchor.getBoundingClientRect();
        const w = m.offsetWidth, h = m.offsetHeight;
        const px = x || r.left, py = y || r.bottom + 6;
        m.style.left = Math.max(8, Math.min(px, innerWidth - w - 8)) + 'px';
        m.style.top = Math.max(8, Math.min(py, innerHeight - h - 8)) + 'px';
        const first = m.querySelector('button');
        if (first) first.focus();
        m.addEventListener('keydown', e => {
            if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
            e.preventDefault();
            const all = Array.from(m.querySelectorAll('button'));
            const i = all.indexOf(document.activeElement);
            all[(i + (e.key === 'ArrowDown' ? 1 : all.length - 1)) % all.length].focus();
        });
    }
    function itemMenu(i, anchor, x, y) {
        if (!win) { send({ t: 'menu', i }); return; }
        const it = items[i];
        if (!it) return;
        const entries = [['Renommer', () => renameDialog(i)]];
        if (items.length > 1) entries.push(['Déplacer', () => moveMenu(i, anchor)]);
        entries.push(['Retirer', () => send({ t: 'remove', i }), 'danger']);
        menuAt(entries, anchor, x, y);
    }
    function moveMenu(i, anchor) {
        const entries = items.map((it, to) => [`En position ${to + 1} (à la place de « ${it.t} »)`, () => send({ t: 'move', i, to })])
            .filter((_, to) => to !== i);
        menuAt(entries, anchor);
    }
    function field(label, value, type) {
        const l = document.createElement('label'); l.className = 'sc-field';
        const s = document.createElement('span'); s.textContent = label; l.appendChild(s);
        const inp = document.createElement('input');
        inp.type = type || 'text'; inp.value = value || ''; inp.spellcheck = false; inp.autocomplete = 'off';
        inp.maxLength = type === 'url' ? 2048 : 40;
        l.appendChild(inp);
        return [l, inp];
    }
    function dialog(title, fields, okLabel, ok) {
        const d = document.createElement('div');
        d.className = 'sc-dialog'; d.setAttribute('role', 'dialog'); d.setAttribute('aria-label', title);
        const h = document.createElement('h3'); h.textContent = title; d.appendChild(h);
        fields.forEach(([l]) => d.appendChild(l));
        const bar = document.createElement('div'); bar.className = 'sc-dlg-actions';
        const no = document.createElement('button'); no.type = 'button'; no.className = 'sc-btn'; no.textContent = 'Annuler';
        const yes = document.createElement('button'); yes.type = 'button'; yes.className = 'sc-btn ok'; yes.textContent = okLabel;
        no.addEventListener('click', closePop);
        const done = () => { if (ok(fields.map(([, inp]) => inp.value)) !== false) closePop(); };
        yes.addEventListener('click', done);
        d.addEventListener('keydown', e => { if (e.key === 'Enter') { e.preventDefault(); done(); } });
        bar.appendChild(no); bar.appendChild(yes); d.appendChild(bar);
        showPop(d);
        const first = fields[0] && fields[0][1];
        if (first) { first.focus(); first.select(); }
    }
    function renameDialog(i) {
        const it = items[i];
        if (!it) return;
        dialog('Renommer', [field('Nom', it.t)], 'OK', ([n]) => {
            if (!n.trim()) return false;
            send({ t: 'rename', i, n: n.trim() });
        });
    }
    function addDialog() {
        dialog("Ajouter à l'accueil", [field('Adresse du site', '', 'url'), field('Nom', '')], 'Ajouter', ([u, n]) => {
            u = u.trim();
            if (!u) return false;
            if (!/^[a-z][a-z0-9+.-]*:/i.test(u)) u = 'https://' + u;
            send({ t: 'add', u, n: n.trim() });
        });
    }

    // ── Bande discrète : s'efface quand on touche l'animation ────────────
    const outside = e => !(e.target.closest && e.target.closest('main, .picker, .picker-bubble, .picker-scrim, .sc-menu, .sc-dialog'));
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
    if (bridge) bridge.onmessage = e => { try { apply(JSON.parse(e.data)); } catch (_) { /* message illisible */ } };
    window.nyxHome = json => { try { apply(JSON.parse(json)); return 1; } catch (_) { return 0; } };
    send({ t: 'get' });
})();
