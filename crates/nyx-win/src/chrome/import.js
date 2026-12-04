// Chrome Nyx (Windows) — « Importer depuis un autre navigateur ». Vue pure :
// navigateurs détectés, tâches, guides et comptes viennent de Rust
// (src/browser_import.rs) dans `overlay.view` ; ici on n'envoie que des
// identifiants du catalogue, des rangs de profil et des cases cochées —
// jamais un chemin. Aucun mot de passe ni identifiant n'arrive ici. Tout
// texte reçu passe par textContent (jamais innerHTML).
'use strict';
(() => {
    const $ = (id) => document.getElementById(id);
    const send = (cmd, extra) => {
        if (window.ipc) window.ipc.postMessage(JSON.stringify(Object.assign({ cmd }, extra)));
    };
    const act = (action, extra) => send('browserImport', Object.assign({ action }, extra));
    const n = (x) => Number(x) || 0;
    const plural = (k, one, many) => `${k} ${k > 1 ? many : one}`;

    const box = $('bimp');
    const title = $('bimp-title');
    const step = $('bimp-step');
    const badge = $('bimp-badge');
    const body = $('bimp-body');
    const error = $('bimp-error');
    const btnClose = $('bimp-close');
    const btnAlt = $('bimp-alt');
    const btnOk = $('bimp-ok');

    const KIND = { bookmarks: 'Favoris', history: 'Historique' };
    const WARN = 'Ce fichier contient tous vos mots de passe en clair : n\'importe quelle personne ou appli qui y ' +
        'accède peut les lire. Supprimez-le maintenant : Nyx écrase son contenu puis l\'efface (il ne passe pas ' +
        'par la Corbeille). Une copie peut subsister ailleurs (OneDrive, sauvegarde) : vérifiez-y aussi.';

    let view = null;
    let key = '';
    let okAction = null;
    let altAction = null;
    let closeAction = null;
    // Choix en cours à l'écran de départ (gardés entre deux rendus).
    let choices = new Map();

    function el(tag, cls, text) {
        const e = document.createElement(tag);
        if (cls) e.className = cls;
        if (text !== undefined) e.textContent = String(text);
        return e;
    }

    function paintBadge(e, initial, color) {
        e.textContent = String(initial || '?');
        e.style.background = /^#[0-9a-f]{6}$/i.test(String(color)) ? String(color) : 'var(--nyx-nebula)';
    }

    function bar(perMille, cls) {
        const b = el('div', 'bi-bar' + (cls ? ' ' + cls : ''));
        b.setAttribute('role', 'progressbar');
        b.setAttribute('aria-valuemin', '0');
        b.setAttribute('aria-valuemax', '100');
        const f = el('div', 'bi-fill');
        b.append(f);
        setBar(b, perMille);
        return b;
    }

    function setBar(b, perMille) {
        const pct = Math.max(0, Math.min(100, n(perMille) / 10));
        b.firstChild.style.width = pct + '%';
        b.setAttribute('aria-valuenow', String(Math.round(pct)));
    }

    function checkMark() {
        const NS = 'http://www.w3.org/2000/svg';
        const svg = document.createElementNS(NS, 'svg');
        svg.setAttribute('viewBox', '0 0 64 64');
        svg.setAttribute('class', 'bi-check');
        svg.setAttribute('aria-hidden', 'true');
        const c = document.createElementNS(NS, 'circle');
        c.setAttribute('cx', '32'); c.setAttribute('cy', '32'); c.setAttribute('r', '29');
        const p = document.createElementNS(NS, 'path');
        p.setAttribute('d', 'M20 33l8 8 16-17');
        svg.append(c, p);
        return svg;
    }

    function buttons(ok, alt, close) {
        btnOk.textContent = ok ? ok[0] : '';
        btnOk.hidden = !ok;
        btnOk.classList.toggle('danger', Boolean(ok && ok[2]));
        okAction = ok ? ok[1] : null;
        btnAlt.textContent = alt ? alt[0] : '';
        btnAlt.hidden = !alt;
        altAction = alt ? alt[1] : null;
        btnClose.textContent = close ? close[0] : '';
        btnClose.hidden = !close;
        closeAction = close ? close[1] : null;
    }

    // ── 1. Choix des navigateurs ─────────────────────────────────────────

    function choiceFor(b, i, firstWithProfiles) {
        if (!choices.has(b.id)) {
            const has = Array.isArray(b.profiles) && b.profiles.length > 0;
            choices.set(b.id, {
                browser: b.id, profile: 0,
                bookmarks: has, history: has,
                // Mots de passe : proposés d'office pour le premier navigateur utilisé.
                passwords: Boolean(b.passwords) && i === firstWithProfiles,
            });
        }
        return choices.get(b.id);
    }

    function option(label, ch, field, enabled) {
        const l = el('label', 'check' + (enabled ? '' : ' off'));
        const input = el('input');
        input.type = 'checkbox';
        input.checked = enabled && Boolean(ch[field]);
        input.disabled = !enabled;
        input.dataset.field = field;
        input.addEventListener('change', () => { ch[field] = input.checked; });
        l.append(input, el('span', '', label));
        return l;
    }

    function renderChoose() {
        title.textContent = 'Importer depuis un autre navigateur';
        step.textContent = '';
        badge.hidden = true;
        const browsers = Array.isArray(view.browsers) ? view.browsers : [];
        body.replaceChildren();
        body.append(el('p', 'sub', browsers.length
            ? 'Cochez ce que Nyx doit reprendre. Rien n\'est modifié dans l\'autre navigateur.'
            : 'Aucun navigateur détecté sur ce PC. Vous pouvez toujours importer un fichier CSV de mots de passe.'));
        const list = el('div', 'bi-list');
        const first = browsers.findIndex((b) => Array.isArray(b.profiles) && b.profiles.length > 0);
        browsers.forEach((b, i) => {
            const ch = choiceFor(b, i, first);
            const profiles = Array.isArray(b.profiles) ? b.profiles : [];
            const row = el('div', 'bi-row');
            row.dataset.browser = String(b.id);
            const bd = el('span', 'bi-badge');
            paintBadge(bd, b.initial, b.color);
            const name = el('div', 'bi-name');
            name.append(el('strong', '', b.name));
            if (profiles.length === 1) name.append(el('small', '', profiles[0].label));
            if (!profiles.length) name.append(el('small', '', 'installé — aucun profil trouvé'));
            if (profiles.length > 1) {
                const sel = el('select', 'bi-profile');
                sel.setAttribute('aria-label', `Profil ${b.name}`);
                profiles.forEach((p, k) => {
                    const o = el('option', '', p.label);
                    o.value = String(k);
                    sel.append(o);
                });
                sel.value = String(ch.profile);
                sel.addEventListener('change', () => {
                    ch.profile = n(sel.value);
                    // Cases Favoris / Historique selon ce que ce profil contient.
                    const p = profiles[ch.profile] || {};
                    row.querySelectorAll('input[data-field="bookmarks"], input[data-field="history"]').forEach((input) => {
                        const ok = Boolean(p[input.dataset.field]);
                        input.disabled = !ok;
                        input.checked = ok && Boolean(ch[input.dataset.field]);
                        input.parentElement.classList.toggle('off', !ok);
                    });
                });
                name.append(sel);
            }
            const prof = profiles[ch.profile] || {};
            const opts = el('div', 'bi-opts');
            opts.append(
                option('Favoris', ch, 'bookmarks', Boolean(prof.bookmarks)),
                option('Historique', ch, 'history', Boolean(prof.history)),
                option(b.passwords ? 'Mots de passe (fichier CSV guidé)' : 'Mots de passe (export impossible)',
                    ch, 'passwords', Boolean(b.passwords)),
            );
            row.append(bd, name, opts);
            list.append(row);
        });
        // Autre gestionnaire : Safari, Bitwarden, 1Password, KeePass (CSV seul).
        if (!choices.has('other')) {
            choices.set('other', { browser: 'other', profile: 0, bookmarks: false, history: false, passwords: !browsers.length });
        }
        const other = el('div', 'bi-row');
        other.dataset.browser = 'other';
        const ob = el('span', 'bi-badge');
        paintBadge(ob, '…', '#5b6190');
        const on = el('div', 'bi-name');
        on.append(el('strong', '', 'Autre gestionnaire'), el('small', '', 'Safari, Bitwarden, 1Password, KeePass…'));
        const oo = el('div', 'bi-opts');
        oo.append(option('Mots de passe (fichier CSV)', choices.get('other'), 'passwords', true));
        other.append(ob, on, oo);
        list.append(other);
        body.append(list);
        body.append(el('p', 'bi-note',
            'Les mots de passe ne sont jamais lus dans l\'autre navigateur : vous les exportez en fichier, ' +
            'guidé pas à pas, et Nyx l\'importe. Nyx garde les 5 000 visites les plus récentes. ' +
            'Rien n\'est remplacé : un favori ou un identifiant déjà présent est conservé.'));
        buttons(['Importer', 'start'], null, ['Annuler', 'close']);
    }

    function startChoices() {
        const items = [];
        body.querySelectorAll('.bi-row').forEach((row) => {
            const ch = choices.get(row.dataset.browser);
            if (ch) items.push({ browser: ch.browser, profile: ch.profile, bookmarks: ch.bookmarks, history: ch.history, passwords: ch.passwords });
        });
        act('start', { items });
    }

    // ── 2. Favoris et historique ─────────────────────────────────────────

    function taskState(t) {
        switch (t.state) {
            case 'pending': return ['En attente', ''];
            case 'running': return [`${Math.round(n(t.perMille) / 10)} %`, ''];
            case 'done': return [t.kind === 'history' ? plural(n(t.count), 'page ajoutée', 'pages ajoutées')
                : plural(n(t.count), 'favori ajouté', 'favoris ajoutés'), 'done'];
            case 'failed': return [`Échec : ${String(t.error || '')}`, 'failed'];
            case 'cancelled': return ['Annulé', 'failed'];
            default: return ['', ''];
        }
    }

    function taskPerMille(t) {
        return t.state === 'running' ? n(t.perMille) : t.state === 'pending' ? 0 : 1000;
    }

    function renderTasks(fresh, summary) {
        const tasks = Array.isArray(view.tasks) ? view.tasks : [];
        if (fresh) {
            const list = el('div', 'bi-tasks');
            list.id = 'bimp-tasks';
            tasks.forEach((t) => {
                const row = el('div', 'bi-task');
                const bd = el('span', 'bi-badge small');
                paintBadge(bd, t.initial, t.color);
                row.append(bd, el('span', 'bi-task-label', `${KIND[t.kind] || ''} — ${t.browser} (${t.profile})`),
                    el('span', 'bi-task-state'));
                if (!summary) row.append(bar(0, 'thin'));
                list.append(row);
            });
            return list;
        }
        return null;
    }

    function updateTasks() {
        const list = $('bimp-tasks');
        if (!list) return;
        const tasks = Array.isArray(view.tasks) ? view.tasks : [];
        tasks.forEach((t, i) => {
            const row = list.children[i];
            if (!row) return;
            const [text, cls] = taskState(t);
            const st = row.querySelector('.bi-task-state');
            st.textContent = text;
            st.className = 'bi-task-state' + (cls ? ' ' + cls : '');
            const b = row.querySelector('.bi-bar');
            if (b) {
                setBar(b, taskPerMille(t));
                b.firstChild.classList.toggle('failed', t.state === 'failed' || t.state === 'cancelled');
            }
        });
        const total = $('bimp-total');
        if (total) setBar(total, view.perMille);
    }

    function renderRunning(fresh) {
        title.textContent = 'Import en cours…';
        badge.hidden = true;
        step.textContent = '';
        if (fresh) {
            body.replaceChildren();
            const total = bar(0);
            total.id = 'bimp-total';
            total.setAttribute('aria-label', 'Avancement de l\'import');
            body.append(total, renderTasks(true, false));
            body.append(el('p', 'bi-note', 'Si un navigateur est ouvert, Nyx lit une copie de ses fichiers : ' +
                'les toutes dernières visites peuvent manquer.'));
        }
        updateTasks();
        buttons(null, view.cancelling ? null : ['Annuler', 'cancel'], null);
        if (view.cancelling) step.textContent = 'Arrêt après l\'étape en cours…';
    }

    // ── 3. Mots de passe (guide par navigateur) ──────────────────────────

    function counts(v) {
        const grid = el('div', 'bi-counts');
        for (const [label, x] of [['Importés', v.imported], ['Déjà présents', v.duplicates],
            ['Conflits (existant gardé)', v.conflicts], ['Ignorés', v.invalid]]) {
            const c = el('div', 'bi-count');
            c.append(el('b', '', n(x)), el('span', '', label));
            grid.append(c);
        }
        return grid;
    }

    function renderPasswords(fresh) {
        const g = view.guide || {};
        const v = g.view || {};
        const stage = String(g.stage);
        const last = n(g.index) >= n(g.count);
        title.textContent = `Mots de passe — ${String(g.browser || '')}`;
        step.textContent = n(g.count) > 1 ? `${n(g.index)} sur ${n(g.count)}` : '';
        badge.hidden = false;
        paintBadge(badge, g.initial, g.color);
        if (stage === 'running') {
            if (fresh || !$('bimp-pwbar')) {
                body.replaceChildren();
                const b = bar(0);
                b.id = 'bimp-pwbar';
                b.setAttribute('aria-label', 'Avancement de l\'import des mots de passe');
                body.append(el('p', 'sub', `${String(v.file || '')} · format ${String(v.format || '')}`), b,
                    el('p', 'sub small', ''));
            }
            setBar($('bimp-pwbar'), v.perMille);
            body.lastChild.textContent = `${n(v.done)} sur ${n(v.total)} · ${n(v.imported)} importés` +
                (n(v.duplicates) ? ` · ${n(v.duplicates)} déjà présents` : '');
            buttons(null, v.cancelling ? null : ['Annuler', 'cancel'], null);
            return;
        }
        if (!fresh) return;
        body.replaceChildren();
        if (stage === 'choose') {
            const ol = el('ol', 'bi-steps');
            (Array.isArray(g.steps) ? g.steps : []).forEach((s) => ol.append(el('li', '', s)));
            body.append(ol);
            const drop = el('div', 'bi-drop' + (view.dragging ? ' over' : ''));
            drop.id = 'bimp-drop';
            drop.append(el('span', '', view.dragging ? 'Lâchez le fichier ici' : 'Déposez le fichier CSV exporté sur cette fenêtre'));
            const pick = el('button', 'pill primary', 'Choisir le fichier CSV…');
            pick.type = 'button';
            pick.addEventListener('click', () => act('pick'));
            drop.append(pick);
            body.append(drop);
            body.append(el('p', 'bi-note', 'Le fichier n\'est jamais copié ; seuls les identifiants des sites web sont repris. ' +
                'Un identifiant déjà enregistré dans Nyx n\'est jamais remplacé.'));
            buttons(g.open ? [String(g.open), 'open'] : null, [last ? 'Passer' : 'Passer ce navigateur', 'skip'],
                ['Fermer', 'close']);
            return;
        }
        if (stage === 'done') {
            body.append(checkMark());
            body.append(el('p', 'sub', v.cancelled ? 'Import interrompu : ce qui a été ajouté est conservé.'
                : `${String(v.file || '')} · format ${String(v.format || '')}`));
            body.append(counts(v));
            const hosts = Array.isArray(v.conflictHosts) ? v.conflictHosts.map(String) : [];
            if (hosts.length) {
                body.append(el('p', 'sub small', `Autre mot de passe déjà enregistré pour : ${hosts.join(', ')}` +
                    (n(v.conflictMore) ? ` et ${n(v.conflictMore)} autre(s)` : '') + '.'));
            }
            body.append(el('p', 'bi-warn', v.deleted ? 'Fichier exporté écrasé puis supprimé.' : WARN));
            const del = v.deleted ? null : ['Supprimer le fichier', 'delete', true];
            buttons(del, [last ? 'Terminer' : 'Navigateur suivant', 'next'], ['Importer un autre fichier', 'pick']);
            return;
        }
        if (stage === 'confirmDelete') {
            body.append(el('p', 'bi-warn', `« ${String(v.file || '')} » va être écrasé puis supprimé définitivement. ` +
                'Cette action est irréversible.'));
            buttons(['Écraser et supprimer', 'deleteConfirmed', true], null, ['Retour', 'back']);
        }
    }

    // ── 4. Résumé ────────────────────────────────────────────────────────

    function renderSummary() {
        title.textContent = 'Import terminé';
        step.textContent = '';
        badge.hidden = true;
        body.replaceChildren(checkMark());
        if (Array.isArray(view.tasks) && view.tasks.length) {
            body.append(renderTasks(true, true));
            updateTasks();
        }
        const results = Array.isArray(view.results) ? view.results : [];
        if (results.length) {
            const ul = el('ul', 'bi-results');
            results.forEach((r) => {
                const li = el('li');
                li.append(el('span', '', `Mots de passe — ${String(r.browser || '')}`),
                    el('span', '', r.summary ? String(r.summary) : 'passé'));
                ul.append(li);
            });
            body.append(ul);
        }
        body.append(el('p', 'bi-note', 'Retrouvez les favoris dans ≡ Favoris et l\'historique dans ⌛ Historique ; ' +
            'les mots de passe importés sont proposés à la connexion sur chaque site.'));
        buttons(['Terminé', 'close'], null, null);
    }

    // ── Rendu ────────────────────────────────────────────────────────────

    function render(overlay) {
        const show = Boolean(overlay) && overlay.kind === 'browserImport' && overlay.view;
        box.hidden = !show;
        if (!show) {
            if (view) { view = null; key = ''; choices = new Map(); }
            return;
        }
        view = overlay.view;
        const g = view.guide || {};
        const k = `${view.stage}|${n(g.index)}|${String(g.stage || '')}|${view.stage === 'passwords' ? view.dragging : ''}|` +
            `${(view.tasks || []).length}|${(view.browsers || []).length}`;
        const fresh = k !== key;
        // Le glisser-déposer ne fait que changer la zone : pas de focus volé.
        const focus = fresh && key.split('|')[0] + key.split('|')[1] + key.split('|')[2] !==
            k.split('|')[0] + k.split('|')[1] + k.split('|')[2];
        key = k;
        switch (view.stage) {
            case 'choose': if (fresh) renderChoose(); break;
            case 'running': renderRunning(fresh); break;
            case 'passwords': renderPasswords(fresh); break;
            case 'summary': if (fresh) renderSummary(); break;
            default: break;
        }
        error.textContent = String(overlay.error || (view.guide && view.guide.error) || '');
        if (focus) (okAction ? btnOk : altAction ? btnAlt : btnClose).focus();
    }

    function run(action) {
        if (!action) return;
        if (action === 'close') send('closeOverlay');
        else if (action === 'start') startChoices();
        else act(action);
    }

    btnOk.addEventListener('click', () => run(okAction));
    btnAlt.addEventListener('click', () => run(altAction));
    btnClose.addEventListener('click', () => run(closeAction));
    box.addEventListener('keydown', (e) => {
        if (e.key !== 'Escape' || !view) return;
        e.preventDefault();
        const g = view.guide || {};
        if (view.stage === 'running' || g.stage === 'running') act('cancel');
        else if (g.stage === 'confirmDelete') act('back');
        else send('closeOverlay');
    });

    window.nyxImport = Object.freeze({
        state(s) { render(s && s.overlay); },
    });
})();
