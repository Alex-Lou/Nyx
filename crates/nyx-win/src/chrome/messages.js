// Messages de Nyx (Windows) — bulles de verre de nuit au lieu des boîtes
// grises de Windows. Une phrase sur ce qui s'est passé, une phrase qui
// rassure, un gros bouton ; le détail technique reste replié sous
// « Détails pour les techs » (rapport en police mono + « Copier le rapport »).
//
// • crash({report, sleeping}) : « Nyx s'est fermé brusquement la dernière
//   fois » (bulle modale ; « Rouvrir mes onglets » si des onglets dorment) ;
// • recovered(details) : « Nyx a évité une fermeture » (petite bulle) ;
// • toast({title, text, details}) : petite info (window.nyx.toast aussi).
//
// Tout texte reçu passe par textContent (jamais innerHTML). La zone
// occupée est annoncée à Rust (`bubble`) : il agrandit le chrome, le
// découpe à cette zone et le passe devant les onglets (comme le menu ⋮).
'use strict';
(() => {
    const $ = (id) => document.getElementById(id);
    const send = (cmd, extra) => {
        if (window.ipc) window.ipc.postMessage(JSON.stringify(Object.assign({ cmd }, extra)));
    };

    const modal = $('msg');
    const ok = $('msg-ok');
    const alt = $('msg-alt');
    const toastBox = $('msg-toast');
    const toastTech = $('msg-toast-tech');
    const TOAST_MS = 5000;
    const TOAST_DETAILS_MS = 15000;
    let toastTimer = 0;
    let altAction = null;

    // ── Zone annoncée à Nyx ─────────────────────────────────────────────
    let lastZone = '';
    let zoneFrame = 0;
    function reportZone() {
        zoneFrame = 0;
        let zone = {};
        if (!modal.hidden) {
            zone = { full: true };
        } else if (!toastBox.hidden) {
            // Position de mise en page (sans transformation) : stable.
            const x = Math.max(0, Math.floor(toastBox.offsetLeft));
            const y = Math.max(0, Math.floor(toastBox.offsetTop));
            zone = { x, y, w: Math.ceil(toastBox.offsetWidth) + 1, h: Math.ceil(toastBox.offsetHeight) + 1 };
        }
        const key = JSON.stringify(zone);
        if (key === lastZone) return;
        lastZone = key;
        send('bubble', zone);
    }
    const zoneChanged = () => {
        if (!zoneFrame) zoneFrame = requestAnimationFrame(reportZone);
    };
    window.addEventListener('resize', zoneChanged);

    // ── Détails pour les techs : repliés, copiables ─────────────────────
    async function copy(button, text) {
        let done = false;
        try {
            if (navigator.clipboard && navigator.clipboard.writeText) {
                await navigator.clipboard.writeText(text);
                done = true;
            }
        } catch (e) { /* repli ci-dessous */ }
        if (!done) {
            const area = document.createElement('textarea');
            area.value = text;
            area.setAttribute('readonly', '');
            area.style.cssText = 'position:fixed;top:0;left:0;opacity:0;pointer-events:none';
            document.body.append(area);
            area.select();
            try { done = document.execCommand('copy'); } catch (e) { done = false; }
            area.remove();
        }
        button.textContent = done ? 'Copié ✓' : 'Copie impossible : sélectionne le texte';
        setTimeout(() => { button.textContent = 'Copier le rapport'; }, 2500);
    }
    document.querySelectorAll('.msg-tech').forEach((d) => {
        const pre = d.querySelector('pre');
        d.querySelector('.msg-copy').addEventListener('click', (e) => copy(e.currentTarget, pre.textContent));
        d.addEventListener('toggle', () => {
            zoneChanged();
            // Détails ouverts : la petite bulle reste jusqu'au ✕.
            if (d === toastTech) armToast();
        });
    });
    function setDetails(details, text) {
        details.open = false;
        details.querySelector('pre').textContent = String(text || '');
        details.hidden = !text;
    }

    // ── Bulle modale ────────────────────────────────────────────────────
    function closeModal() {
        if (modal.hidden) return;
        modal.hidden = true;
        altAction = null;
        zoneChanged();
    }
    ok.addEventListener('click', closeModal);
    alt.addEventListener('click', () => {
        const action = altAction;
        closeModal();
        if (action) action();
    });
    modal.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') {
            e.preventDefault();
            closeModal();
        }
    });

    function showModal(m) {
        $('msg-title').textContent = m.title;
        $('msg-text').textContent = m.text;
        $('msg-more').textContent = m.more || '';
        $('msg-more').hidden = !m.more;
        ok.textContent = m.ok || 'Continuer';
        alt.textContent = m.alt || '';
        alt.hidden = !m.alt;
        altAction = m.alt ? m.onAlt : null;
        setDetails($('msg-tech'), m.details);
        modal.hidden = false;
        zoneChanged();
        ok.focus();
    }

    // ── Petite info ─────────────────────────────────────────────────────
    function hideToast() {
        clearTimeout(toastTimer);
        toastTimer = 0;
        if (toastBox.hidden) return;
        toastBox.hidden = true;
        zoneChanged();
    }
    // Minuterie : coupée tant que la souris est dessus ou les détails ouverts.
    function armToast() {
        clearTimeout(toastTimer);
        toastTimer = 0;
        if (toastBox.hidden || toastTech.open || toastBox.matches(':hover')) return;
        toastTimer = setTimeout(hideToast, toastTech.hidden ? TOAST_MS : TOAST_DETAILS_MS);
    }
    toastBox.addEventListener('mouseenter', () => { clearTimeout(toastTimer); toastTimer = 0; });
    toastBox.addEventListener('mouseleave', armToast);
    $('msg-toast-x').addEventListener('click', hideToast);
    toastBox.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') hideToast();
    });

    // Sous la barre (et la question, le bandeau de mise à jour s'ils sont là).
    function placeToast() {
        let top = 0;
        for (const id of ['strip', 'bar', 'prompt', 'update', 'find']) {
            const el = $(id);
            if (el && !el.hidden) top = Math.max(top, el.getBoundingClientRect().bottom);
        }
        toastBox.style.setProperty('--msg-top', `${Math.round(top) || 80}px`);
    }

    function showToast(m) {
        const title = String((m && m.title) || '');
        const text = String((m && m.text) || '');
        $('msg-toast-title').textContent = title;
        $('msg-toast-text').textContent = text;
        toastBox.classList.toggle('plain', !title);
        setDetails(toastTech, m && m.details);
        placeToast();
        // Réaffichée : l'animation repart.
        toastBox.hidden = true;
        void toastBox.offsetWidth;
        toastBox.hidden = false;
        zoneChanged();
        armToast();
    }

    window.nyxMessages = Object.freeze({
        crash(v) {
            const sleeping = Boolean(v && v.sleeping);
            showModal({
                title: "Nyx s'est fermé brusquement la dernière fois",
                text: 'Désolé. Tes onglets, favoris et mots de passe sont intacts.',
                more: sleeping ? 'La page ouverte à ce moment-là attend en sommeil.' : '',
                ok: 'Continuer',
                alt: sleeping ? 'Rouvrir mes onglets' : '',
                onAlt: () => send('crashReopen'),
                details: String((v && v.report) || ''),
            });
        },
        recovered(details) {
            showToast({ title: 'Nyx a évité une fermeture', text: 'Tout va bien, tu peux continuer.', details: String(details || '') });
        },
        toast(m) {
            showToast(m || {});
        },
        /** Échap (raccourci global de Nyx) : toute bulle se ferme. */
        closeAll() {
            closeModal();
            hideToast();
        },
    });
    // Un clic sur le voile, hors de la bulle : comme « Continuer ».
    modal.addEventListener('click', (e) => {
        if (e.target === modal) closeModal();
    });
})();
