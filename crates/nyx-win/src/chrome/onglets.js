// Chrome Nyx (Windows) — onglets : suggestions de la barre d'adresse, vue
// des onglets (grille), onglets privés, annonce « Onglet fermé ». Vue pure
// comme chrome.js : classement, règles de confidentialité et requêtes
// réseau sont décidés par Rust (src/suggest.rs, src/overview.rs,
// src/private.rs). Tout texte reçu passe par textContent (jamais innerHTML).
// Chargé AVANT chrome.js : ses écouteurs de la barre d'adresse passent en
// premier (Échap ferme d'abord la liste).
'use strict';
(() => {
    const $ = (id) => document.getElementById(id);
    const send = (cmd, extra) => {
        if (window.ipc) window.ipc.postMessage(JSON.stringify(Object.assign({ cmd }, extra)));
    };

    // Masque (onglets privés), dessiné ici : aucune ressource externe.
    const SVG = 'http://www.w3.org/2000/svg';
    const MASK_PATH = 'M2.5 8.2C2.5 6.9 3.5 6 4.8 6h14.4c1.3 0 2.3.9 2.3 2.2v1.6c0 4-2.8 7.2-6 7.2-1.7 ' +
        '0-2.6-1.1-3.5-2.6-.9 1.5-1.8 2.6-3.5 2.6-3.2 0-6-3.2-6-7.2zM6.6 10.6c0 .9 1 1.5 2 1.5s2-.6 ' +
        '2-1.5-1-1.4-2-1.4-2 .5-2 1.4zm6.8 0c0 .9 1 1.5 2 1.5s2-.6 2-1.5-1-1.4-2-1.4-2 .5-2 1.4z';
    function maskIcon() {
        const svg = document.createElementNS(SVG, 'svg');
        svg.setAttribute('viewBox', '0 0 24 24');
        svg.setAttribute('class', 'mask');
        svg.setAttribute('aria-hidden', 'true');
        const path = document.createElementNS(SVG, 'path');
        path.setAttribute('d', MASK_PATH);
        path.setAttribute('fill-rule', 'evenodd');
        svg.append(path);
        return svg;
    }

    // ── Suggestions ─────────────────────────────────────────────────────
    // Requête regroupée (DEBOUNCE_MS) puis envoyée à Rust avec un numéro :
    // toute réponse d'un autre numéro est ignorée (requête périmée).
    const url = $('url');
    const form = $('go');
    const box = $('suggest');
    const DEBOUNCE_MS = 120;
    const MIN_WIDTH = 240;
    const MAX_ROWS = 6;
    const ICONS = { bookmark: '★', history: '⌛', search: '⌕' };
    const KIND_LABEL = { bookmark: 'Favori', history: 'Historique', search: 'Recherche' };
    let seq = 0;
    let timer = 0;
    let rows = [];
    let sel = -1;
    let typed = '';
    let asked = false;

    const nextSeq = () => { seq = (seq % 4000000000) + 1; return seq; };

    // Position de la liste (mêmes règles que suggest::Dropdown::rect).
    function place() {
        const r = url.getBoundingClientRect();
        const left = Math.max(0, Math.round(r.left));
        const width = Math.max(0, Math.round(r.width));
        const w = Math.min(Math.max(MIN_WIDTH, width), window.innerWidth);
        box.style.left = Math.max(0, Math.min(left, window.innerWidth - w)) + 'px';
        box.style.width = w + 'px';
        return { left, width };
    }

    function ask() {
        timer = 0;
        const text = url.value;
        if (!text.trim() || document.activeElement !== url) {
            closeList();
            return;
        }
        typed = text;
        asked = true;
        const g = place();
        send('suggest', { text, seq: nextSeq(), left: g.left, width: g.width });
    }

    function closeList() {
        clearTimeout(timer);
        timer = 0;
        rows = [];
        sel = -1;
        box.hidden = true;
        box.replaceChildren();
        url.setAttribute('aria-expanded', 'false');
        url.removeAttribute('aria-activedescendant');
        if (asked) {
            asked = false;
            nextSeq();
            send('suggestClose');
        }
    }

    function highlight() {
        Array.from(box.children).forEach((el, i) => el.classList.toggle('on', i === sel));
        if (sel >= 0) url.setAttribute('aria-activedescendant', 'sg-' + sel);
        else url.removeAttribute('aria-activedescendant');
    }

    function pick(i) {
        const r = rows[i];
        if (!r) return;
        url.value = String(r.value);
        closeList();
        form.requestSubmit();
    }

    function rowElement(r, i) {
        const kind = ICONS[r.kind] ? r.kind : 'history';
        const el = document.createElement('div');
        el.className = 'sg-row ' + kind;
        el.id = 'sg-' + i;
        el.setAttribute('role', 'option');
        const ico = document.createElement('span');
        ico.className = 'sg-ico';
        ico.textContent = ICONS[kind];
        ico.title = KIND_LABEL[kind];
        const title = document.createElement('span');
        title.className = 'sg-title';
        title.textContent = String(r.title || r.value || '');
        const link = document.createElement('span');
        link.className = 'sg-url';
        link.textContent = kind === 'search' ? '' : String(r.url || '');
        el.append(ico, title, link);
        el.addEventListener('mousedown', (e) => e.preventDefault());
        el.addEventListener('mousemove', () => { if (sel !== i) { sel = i; highlight(); } });
        el.addEventListener('click', () => pick(i));
        return el;
    }

    function renderSuggestions(v) {
        if (!v || v.seq !== seq || document.activeElement !== url) return;
        rows = Array.isArray(v.rows) ? v.rows.slice(0, MAX_ROWS) : [];
        sel = -1;
        box.replaceChildren(...rows.map(rowElement));
        box.hidden = rows.length === 0;
        url.setAttribute('aria-expanded', String(rows.length > 0));
        if (rows.length) place();
        highlight();
    }

    url.setAttribute('aria-autocomplete', 'list');
    url.setAttribute('aria-controls', 'suggest');
    url.setAttribute('aria-expanded', 'false');
    url.addEventListener('input', () => {
        clearTimeout(timer);
        if (!url.value.trim()) {
            closeList();
            return;
        }
        timer = setTimeout(ask, DEBOUNCE_MS);
    });
    url.addEventListener('keydown', (e) => {
        if (box.hidden || !rows.length) {
            if (e.key === 'Escape' && (timer || asked)) closeList();
            return;
        }
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
            e.preventDefault();
            const n = rows.length + 1; // -1 = texte tapé
            sel = ((sel + 1 + (e.key === 'ArrowDown' ? 1 : -1) + n) % n) - 1;
            url.value = sel < 0 ? typed : String(rows[sel].value);
            highlight();
        } else if (e.key === 'Escape') {
            // Échap ferme d'abord la liste (chrome.js ne voit pas la touche).
            e.preventDefault();
            e.stopImmediatePropagation();
            url.value = typed;
            closeList();
        }
    });
    url.addEventListener('blur', closeList);
    form.addEventListener('submit', closeList);
    window.addEventListener('resize', closeList);

    // ── Annonce « Onglet fermé — Rouvrir » ──────────────────────────────
    const snack = $('snack');
    const SNACK_MS = 5000;
    let snackTimer = 0;
    function hideSnack() {
        clearTimeout(snackTimer);
        snackTimer = 0;
        snack.hidden = true;
    }
    $('snack-undo').addEventListener('click', () => {
        hideSnack();
        send('reopenClosed', { index: 0 });
    });

    // ── Vue des onglets ─────────────────────────────────────────────────
    const gridBox = $('grid');
    const gridCount = $('grid-count');
    let gridOpen = false;

    function cardElement(c, priv) {
        const el = document.createElement('div');
        el.className = 'card-tab' + (c.active ? ' active' : '') + (priv ? ' private' : '') + (c.asleep ? ' asleep' : '');
        el.tabIndex = 0;
        el.setAttribute('role', 'button');
        const title = String(c.title || 'Nouvel onglet');
        el.setAttribute('aria-label', (priv ? 'Onglet privé : ' : 'Onglet : ') + title);
        el.title = title;

        const head = document.createElement('div');
        head.className = 'card-title';
        const label = document.createElement('span');
        label.className = 'label';
        label.textContent = title;
        const close = document.createElement('button');
        close.type = 'button';
        close.className = 'card-close';
        close.textContent = '×';
        close.title = "Fermer l'onglet";
        close.setAttribute('aria-label', "Fermer l'onglet " + title);
        close.addEventListener('click', (e) => {
            e.stopPropagation();
            send('closeTab', { id: c.id });
        });
        if (priv) head.append(maskIcon());
        head.append(label, close);

        const prev = document.createElement('div');
        prev.className = 'card-prev';
        const thumb = typeof c.thumb === 'string' && c.thumb.startsWith('data:image/png;base64,') ? c.thumb : '';
        if (thumb) {
            const img = document.createElement('img');
            img.alt = '';
            img.src = thumb;
            prev.append(img);
        } else if (priv) {
            prev.append(maskIcon());
        } else {
            const letter = document.createElement('span');
            letter.className = 'letter';
            letter.textContent = (String(c.url || '').replace(/^[a-z]+:\/\/(www\.)?/i, '') || title).charAt(0).toUpperCase();
            prev.append(letter);
        }
        const link = document.createElement('span');
        link.className = 'card-url';
        link.textContent = String(c.url || '');
        prev.append(link);
        el.append(head, prev);

        const choose = () => send('selectTab', { id: c.id });
        el.addEventListener('click', choose);
        el.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); choose(); }
            else if (e.key === 'Delete') { e.preventDefault(); send('closeTab', { id: c.id }); }
        });
        el.addEventListener('auxclick', (e) => { if (e.button === 1) send('closeTab', { id: c.id }); });
        return el;
    }

    function recentElement(r) {
        const el = document.createElement('div');
        el.className = 'recent-row';
        el.tabIndex = 0;
        el.setAttribute('role', 'button');
        const ico = document.createElement('span');
        ico.className = 'ico';
        ico.textContent = '↺';
        const label = document.createElement('span');
        label.className = 'label';
        label.textContent = String(r.title || r.url || '');
        const link = document.createElement('span');
        link.className = 'url';
        link.textContent = String(r.url || '');
        el.append(ico, label, link);
        el.title = 'Rouvrir ' + label.textContent;
        const reopen = () => send('reopenClosed', { index: Number(r.index) || 0 });
        el.addEventListener('click', reopen);
        el.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); reopen(); } });
        return el;
    }

    function renderGrid(g) {
        if (!g) return;
        const normal = Array.isArray(g.tabs) ? g.tabs : [];
        const priv = Array.isArray(g.private) ? g.private : [];
        const closed = Array.isArray(g.closed) ? g.closed : [];
        const focused = document.activeElement && gridBox.contains(document.activeElement)
            ? document.activeElement.getAttribute('aria-label') : '';
        const total = normal.length + priv.length;
        gridCount.textContent = total > 1 ? `${total} ouverts` : `${total} ouvert`;
        $('grid-normal-head').textContent = `Onglets · ${normal.length}`;
        $('grid-normal').replaceChildren(...normal.map((c) => cardElement(c, false)));
        $('grid-normal-head').hidden = normal.length === 0;
        $('grid-private-head').replaceChildren(maskIcon(), document.createTextNode(`Privés · ${priv.length}`));
        $('grid-private').replaceChildren(...priv.map((c) => cardElement(c, true)));
        $('grid-private-head').hidden = priv.length === 0;
        $('grid-private').hidden = priv.length === 0;
        $('grid-recent').replaceChildren(...closed.map(recentElement));
        $('grid-recent-head').hidden = closed.length === 0;
        $('grid-recent').hidden = closed.length === 0;
        const again = focused && Array.from(gridBox.querySelectorAll('[aria-label]'))
            .find((el) => el.getAttribute('aria-label') === focused);
        if (again) again.focus();
    }

    $('grid-new').addEventListener('click', () => send('newTab'));
    $('grid-new-private').addEventListener('click', () => send('newPrivateTab'));
    $('grid-close').addEventListener('click', () => send('closeOverlay'));
    // Échap ferme la grille, où que soit le focus dans le chrome.
    document.addEventListener('keydown', (e) => {
        if (gridOpen && e.key === 'Escape') { e.preventDefault(); send('closeOverlay'); }
    });
    $('grid-btn').addEventListener('click', () => send('tabGrid'));

    const urlMask = $('url-mask');

    window.nyxOnglets = Object.freeze({
        /** Lignes de suggestion `{seq, rows}` (suggest::View). */
        suggestions: renderSuggestions,
        /** Onglet normal fermé : « Onglet fermé — Rouvrir » pendant 5 s. */
        closed() {
            $('snack-text').textContent = 'Onglet fermé';
            snack.hidden = false;
            clearTimeout(snackTimer);
            snackTimer = setTimeout(hideSnack, SNACK_MS);
        },
        /** Rouvert (ou plus rien à rouvrir) : l'annonce disparaît. */
        hideClosed: hideSnack,
        /** Contenu de la grille (overview::Grid). */
        grid: renderGrid,
        /** État général (appelé par chrome.js à chaque mise à jour). */
        state(s) {
            const priv = Boolean(s.private);
            document.body.classList.toggle('private', priv);
            // Élément SVG : pas de propriété `hidden`, l'attribut seulement.
            urlMask.toggleAttribute('hidden', !priv);
            url.placeholder = priv ? 'Recherche privée' : 'Rechercher';
            const open = Boolean(s.overlay) && s.overlay.kind === 'tabGrid';
            gridBox.hidden = !open;
            document.body.classList.toggle('grid-open', open);
            if (open && !gridOpen) {
                closeList();
                const first = gridBox.querySelector('.card-tab.active') || $('grid-close');
                first.focus();
            }
            gridOpen = open;
            if (s.overlay) closeList();
            if (!s.canReopen) hideSnack();
        },
        /** Onglet de la barre : teinte et masque s'il est privé. */
        decorateTab(el, t) {
            if (!t.private) return;
            el.classList.add('private');
            el.title = 'Onglet privé — ' + el.title;
            const dot = el.querySelector('.dot');
            if (dot) dot.replaceWith(maskIcon());
        },
    });
})();
