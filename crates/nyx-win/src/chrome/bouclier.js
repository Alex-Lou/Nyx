// Chrome Nyx (Windows) — NyxGuard : bouclier à côté de la barre d'adresse
// (compteur discret, comme Brave) et sa bulle : éléments bloqués,
// « Autoriser ce site » / « Réactiver NyxGuard », « Signaler un problème »
// (note locale, rien n'est envoyé), « Réglages NyxGuard ». Vue pure : l'état
// vient de Rust (src/bouclier.rs, `shield` de l'état du chrome), les
// commandes repartent closes. Tout texte passe par textContent.
// Chargé AVANT chrome.js, qui appelle `nyxBouclier.state(état)`.
'use strict';
(() => {
    const $ = (id) => document.getElementById(id);
    const send = (cmd, extra) => {
        if (window.ipc) window.ipc.postMessage(JSON.stringify(Object.assign({ cmd }, extra)));
    };
    // Largeur de la bulle : bouclier::POP_WIDTH (et bouclier.css).
    const POP_WIDTH = 272;
    const btn = $('shield');
    const count = $('shield-count');
    const pop = $('shield-pop');
    const allow = $('shield-allow');
    let open = false;
    let left = 0;

    const plural = (n, word) => `${n} ${word}${n > 1 ? 's' : ''}`;

    function place() {
        const r = btn.getBoundingClientRect();
        left = Math.max(0, Math.round(r.left));
        const x = Math.max(0, Math.min(left, window.innerWidth - POP_WIDTH));
        pop.style.left = x + 'px';
    }

    function state(s) {
        const sh = s && s.shield;
        btn.hidden = !sh;
        const wasOpen = open;
        open = Boolean(sh && sh.open);
        pop.hidden = !open;
        btn.setAttribute('aria-expanded', String(open));
        if (!sh) return;
        const n = Math.max(0, Number(sh.blocked) || 0);
        const allowed = Boolean(sh.allowed);
        count.textContent = allowed || !n ? '' : (n > 999 ? '999+' : String(n));
        btn.classList.toggle('off', allowed);
        const title = allowed ? 'NyxGuard désactivé sur ce site' : `NyxGuard : ${plural(n, 'élément')} ${n > 1 ? 'bloqués' : 'bloqué'}`;
        btn.title = title;
        btn.setAttribute('aria-label', title);
        $('shield-host').textContent = String(sh.host || '');
        $('shield-n').textContent = allowed
            ? 'NyxGuard est désactivé sur ce site.'
            : `${plural(n, 'élément')} ${n > 1 ? 'bloqués' : 'bloqué'} sur cette page`;
        allow.textContent = allowed ? 'Réactiver NyxGuard' : 'Autoriser ce site';
        allow.classList.toggle('primary', !allowed);
        if (open) {
            place();
            if (!wasOpen) allow.focus();
        } else if (wasOpen && pop.contains(document.activeElement)) {
            btn.focus();
        }
    }

    const close = () => { if (open) send('shield', { open: false }); };
    btn.addEventListener('click', () => {
        place();
        send('shield', { open: !open, left });
    });
    allow.addEventListener('click', () => send('shieldAction', { action: 'allowSite' }));
    $('shield-report').addEventListener('click', () => send('shieldAction', { action: 'report' }));
    $('shield-settings').addEventListener('click', () => send('shieldAction', { action: 'settings' }));
    pop.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') {
            e.preventDefault();
            btn.focus();
            close();
        }
    });
    document.addEventListener('mousedown', (e) => {
        if (open && !pop.contains(e.target) && !btn.contains(e.target)) close();
    });
    // Clic dans la page (hors de la WebView du chrome) : le chrome perd le focus.
    window.addEventListener('blur', close);

    window.nyxBouclier = Object.freeze({ state });
})();
