/* Nyx — Nouvel onglet : sélecteur d'ambiance.
 *
 * Bulle de verre ronde en bas au centre → panneau qui se déplie vers le
 * haut avec une vignette par thème. Toucher une vignette applique le thème
 * tout de suite sans fermer ; « Valider » / « Annuler » apparaissent dès
 * que le choix diffère du thème enregistré. Toucher hors du panneau ou
 * Échap = annuler. Le choix validé est enregistré (localStorage
 * `nyx.theme`, cf. core.js).
 *
 * Accessibilité : bouton avec aria-expanded / aria-controls, focus piégé
 * dans le panneau ouvert, flèches pour passer d'une vignette à l'autre,
 * Échap, retour du focus sur la bulle à la fermeture.
 * Vignettes : petits croquis Canvas-2D dessinés UNE fois par palette, et
 * seulement à la première ouverture (rien au chargement de la page).
 *
 * Options d'un thème (`options` : { label, items: [{ id, label }], get(),
 * set(id) }, ex. la population du Récif) : rangée de pastilles sous sa
 * vignette, visible quand le thème est choisi ou survolé (souris, clavier) ;
 * une pastille applique et enregistre son choix tout de suite (et choisit
 * le thème s'il ne l'était pas), indépendamment de « Valider ».
 */
(function () {
    'use strict';
    const NT = window.NyxNT;
    const $ = id => document.getElementById(id);
    let bubble, panel, grid, scrim, curEl, okBtn, cancelBtn;
    let saved = NT.defaultTheme || 'nebula', open = false, painted = false, built = false;
    let hoverId = null, hoverTimer = 0;

    function tiles() { return Array.from(grid.querySelectorAll('.picker-tile')); }
    function optRows() { return Array.from(grid.querySelectorAll('.picker-opts')); }

    // Rangée de pastilles d'un thème qui a des options.
    function optionsRow(t) {
        const row = document.createElement('div');
        row.className = 'picker-opts'; row.dataset.for = t.id;
        row.setAttribute('role', 'group'); row.setAttribute('aria-label', t.options.label + ' · ' + t.name);
        const h = document.createElement('span'); h.className = 'picker-opts-h'; h.textContent = t.options.label; row.appendChild(h);
        for (const it of t.options.items) {
            const c = document.createElement('button');
            c.type = 'button'; c.className = 'picker-chip'; c.dataset.opt = it.id; c.textContent = it.label;
            row.appendChild(c);
        }
        row.addEventListener('mouseenter', () => hover(t.id));
        row.addEventListener('mouseleave', () => hover(null));
        return row;
    }
    // Survol (souris) ou focus clavier d'une vignette ou de sa rangée ; la
    // sortie attend un peu, pour passer de la vignette aux pastilles.
    function hover(id) {
        clearTimeout(hoverTimer);
        if (id) { hoverId = id; syncOpts(); } else hoverTimer = setTimeout(() => { hoverId = null; syncOpts(); }, 280);
    }
    function syncOpts() {
        const list = NT.themes();
        for (const row of optRows()) {
            const t = list.find(x => x.id === row.dataset.for);
            const on = !!t && (NT.current() === t.id || hoverId === t.id || row.contains(document.activeElement));
            row.classList.toggle('on', on);
            if (!t) continue;
            const v = t.options.get();
            for (const c of row.querySelectorAll('.picker-chip')) c.setAttribute('aria-pressed', c.dataset.opt === v ? 'true' : 'false');
        }
    }

    function build() {
        const list = NT.themes();
        grid.textContent = '';
        list.forEach((t, i) => {
            const b = document.createElement('button');
            b.type = 'button'; b.className = 'picker-tile'; b.dataset.id = t.id;
            b.style.transitionDelay = (i * 22) + 'ms';
            const c = document.createElement('canvas'); c.setAttribute('aria-hidden', 'true');
            b.appendChild(c);
            const name = document.createElement('span'); name.className = 'picker-name'; name.textContent = t.name; b.appendChild(name);
            if (t.isNew) { const n = document.createElement('span'); n.className = 'picker-new'; n.textContent = 'nouveau'; b.appendChild(n); }
            grid.appendChild(b);
            if (t.options) {
                b.addEventListener('mouseenter', () => hover(t.id));
                b.addEventListener('mouseleave', () => hover(null));
                b.addEventListener('focus', () => hover(t.id));
                b.addEventListener('blur', () => hover(null));
                grid.appendChild(optionsRow(t));
            }
        });
        built = true; painted = false;
    }

    // Vignettes : fond bg→bg2 puis croquis du thème (mélange additif en sombre).
    function paint() {
        const p = NT.pal, list = NT.themes();
        const px = Math.round(96 * Math.min(2, window.devicePixelRatio || 1));
        for (const b of tiles()) {
            const t = list.find(x => x.id === b.dataset.id), c = b.querySelector('canvas');
            c.width = c.height = px;
            const g = c.getContext('2d');
            g.setTransform(px / 96, 0, 0, px / 96, 0, 0);
            const bg = g.createLinearGradient(0, 0, 0, 96);
            bg.addColorStop(0, NT.hex255(p.bg)); bg.addColorStop(1, NT.hex255(p.bg2));
            g.fillStyle = bg; g.fillRect(0, 0, 96, 96);
            g.globalCompositeOperation = p.light ? 'source-over' : 'lighter';
            if (t && t.thumb) { try { t.thumb(g, 96, p); } catch (e) { console.error('[Nyx][vignette ' + t.id + ']', e); } }
            g.globalCompositeOperation = 'source-over'; g.globalAlpha = 1;
        }
        painted = true;
    }

    function sync(id) {
        const t = NT.themes().find(x => x.id === id);
        curEl.textContent = t ? t.name : '';
        for (const b of tiles()) {
            const on = b.dataset.id === id;
            b.classList.toggle('on', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');
        }
        panel.classList.toggle('dirty', id !== saved);
        syncOpts();
    }

    function setOpen(on) {
        if (on === open) return;
        open = on;
        if (on) {
            // Ambiance posée depuis l'app après le chargement (accueil de
            // première ouverture) : c'est elle la référence d'« Annuler ».
            const s = NT.saved();
            if (s && NT.themes().some(t => t.id === s)) saved = s;
            if (!built) build();
            if (!painted) paint();
            sync(NT.current());
        }
        panel.classList.toggle('open', on);
        panel.setAttribute('aria-hidden', on ? 'false' : 'true');
        scrim.hidden = !on;
        bubble.setAttribute('aria-expanded', on ? 'true' : 'false');
        if (on) {
            const cur = grid.querySelector('.picker-tile.on') || tiles()[0];
            if (cur) cur.focus({ preventScroll: false });
        } else if (panel.contains(document.activeElement) || document.activeElement === document.body) {
            bubble.focus();
        }
    }
    function validate() { saved = NT.current() || NT.defaultTheme || 'nebula'; NT.save(saved); sync(saved); setOpen(false); }
    function cancel() { if (NT.current() !== saved) NT.use(saved); setOpen(false); }

    // Éléments atteignables au clavier dans le panneau (Valider / Annuler
    // seulement quand ils sont visibles).
    function focusables() {
        const f = tiles();
        for (const row of optRows()) if (row.classList.contains('on')) f.splice(f.indexOf(grid.querySelector('.picker-tile[data-id="' + row.dataset.for + '"]')) + 1, 0, ...row.querySelectorAll('.picker-chip'));
        if (panel.classList.contains('dirty')) f.push(cancelBtn, okBtn);
        return f;
    }

    function init() {
        bubble = $('picker-bubble'); panel = $('picker'); grid = $('picker-grid'); scrim = $('picker-scrim');
        curEl = $('picker-cur'); okBtn = $('picker-ok'); cancelBtn = $('picker-cancel');
        if (!bubble || !panel || !grid) return;
        const s = NT.saved();
        saved = s && NT.themes().some(t => t.id === s) ? s : (NT.defaultTheme || 'nebula');
        if (NT.current() && NT.current() !== saved) saved = NT.current();

        bubble.addEventListener('click', () => { if (open) cancel(); else setOpen(true); });
        grid.addEventListener('click', e => {
            const c = e.target.closest('.picker-chip');
            if (c) {
                const id = c.closest('.picker-opts').dataset.for, t = NT.themes().find(x => x.id === id);
                if (!t) return;
                t.options.set(c.dataset.opt);
                if (NT.current() !== id) NT.use(id);
                sync(NT.current());
                return;
            }
            const b = e.target.closest('.picker-tile');
            if (!b) return;
            NT.use(b.dataset.id);
            sync(NT.current());
        });
        okBtn.addEventListener('click', validate);
        cancelBtn.addEventListener('click', cancel);
        scrim.addEventListener('pointerdown', e => { e.preventDefault(); cancel(); });
        document.addEventListener('keydown', e => {
            if (!open) return;
            if (e.key === 'Escape') { e.preventDefault(); cancel(); return; }
            if (e.key === 'Tab') {   // piège à focus
                const f = focusables(), i = f.indexOf(document.activeElement);
                if (!f.length) return;
                e.preventDefault();
                const n = e.shiftKey ? (i <= 0 ? f.length - 1 : i - 1) : (i < 0 || i >= f.length - 1 ? 0 : i + 1);
                f[n].focus();
                return;
            }
            const T = tiles(), i = T.indexOf(document.activeElement);
            if (i < 0) return;
            const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 3, ArrowUp: -3 }[e.key];
            if (step) { e.preventDefault(); T[Math.max(0, Math.min(T.length - 1, i + step))].focus(); }
        });
        NT.onChange(id => { if (built) sync(id); });
        // Palette changée : vignettes redessinées à la prochaine ouverture (ou tout de suite si ouvert).
        NT.onPalette(() => { painted = false; if (open) paint(); });
        // Thème GL indisponible (contexte perdu…) : liste refaite à la prochaine ouverture.
        NT.glCanvas.addEventListener('webglcontextlost', () => { built = false; });
        NT.glCanvas.addEventListener('webglcontextrestored', () => { built = false; });
    }

    document.addEventListener('DOMContentLoaded', init);
})();
