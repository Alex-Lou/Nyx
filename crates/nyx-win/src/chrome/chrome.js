// Chrome Nyx (Windows) — vue pure : n'a AUCUNE logique de navigation.
// Envoie des commandes JSON à Rust (window.ipc) et affiche l'état reçu via
// window.nyx.update(). Tout texte reçu passe par textContent / value
// (jamais innerHTML). Les passphrases saisies ici partent vers Rust puis
// les champs sont vidés aussitôt ; elles ne sont jamais stockées côté JS.
'use strict';
(() => {
    const $ = (id) => document.getElementById(id);
    const send = (cmd, extra) => {
        if (window.ipc) window.ipc.postMessage(JSON.stringify(Object.assign({ cmd }, extra)));
    };

    const tabs = $('tabs');
    const url = $('url');
    const back = $('back');
    const forward = $('forward');
    const reload = $('reload');
    const star = $('star');
    const progress = $('progress');
    const prompt = $('prompt');

    // Écran du coffre.
    const lock = $('lock');
    const passOld = $('pass-old');
    const pass = $('pass');
    const confirm = $('confirm');
    const capsuleBox = $('capsule');
    const capsuleOpt = $('capsule-opt');
    const capsuleImport = $('capsule-import');
    const capsulePass = $('capsule-pass');
    const capsuleMsg = $('capsule-msg');
    const capsuleCmd = $('capsule-cmd');
    const capsuleRetry = $('capsule-retry');
    const lockError = $('lock-error');
    const lockOk = $('lock-ok');
    const lockAlt = $('lock-alt');
    const lockCancel = $('lock-cancel');

    // Appareils liés (panneau distinct, sans aucun champ secret).
    const pairBox = $('pair');
    const pairQr = $('pair-qr');
    const pairTimer = $('pair-timer');
    const pairManual = $('pair-manual');
    const pairManualCode = $('pair-manual-code');
    const pairAddr = $('pair-addr');
    const pairCode = $('pair-code');
    const pairHint = $('pair-hint');
    const pairOk = $('pair-ok');
    const pairCancel = $('pair-cancel');
    const LOCK_KINDS = ['welcome', 'unlock', 'capsule', 'master', 'backup'];
    let pairTimerId = 0;

    let shownUrl = '';
    let loading = false;
    let promptId = 0;
    let overlay = null;
    let capsuleCommand = '';
    // Bienvenue : champs du mot de passe principal révélés ?
    let defining = false;

    function tabElement(t) {
        const el = document.createElement('div');
        el.className = 'tab' + (t.active ? ' active' : '') + (t.loading ? ' loading' : '');
        el.setAttribute('role', 'tab');
        el.setAttribute('aria-selected', String(t.active));
        el.title = t.title;

        const dot = document.createElement('span');
        dot.className = 'dot';
        const label = document.createElement('span');
        label.className = 'label';
        label.textContent = t.title;
        const close = document.createElement('button');
        close.className = 'close';
        close.textContent = '×';
        close.title = "Fermer l'onglet (Ctrl+W)";
        close.addEventListener('click', (e) => {
            e.stopPropagation();
            send('closeTab', { id: t.id });
        });

        el.addEventListener('mousedown', (e) => {
            if (e.button === 0) send('selectTab', { id: t.id });
        });
        el.addEventListener('auxclick', (e) => {
            if (e.button === 1) send('closeTab', { id: t.id });
        });
        el.append(dot, label, close);
        // Onglet privé : teinte + masque (onglets.js).
        if (window.nyxOnglets) window.nyxOnglets.decorateTab(el, t);
        return el;
    }

    function setLoading(on) {
        loading = on;
        reload.textContent = on ? '✕' : '⟳';
        reload.title = on ? 'Arrêter (Échap)' : 'Recharger (F5)';
        progress.classList.toggle('on', on);
    }

    function clearSecrets() {
        passOld.value = '';
        pass.value = '';
        confirm.value = '';
        capsulePass.value = '';
    }

    const CAPSULE_MSG = {
        probing: 'Recherche de la capsule Nyx (WSL)…',
        found: '',
        missing: 'Aucun coffre Nyx dans la capsule.',
        unreachable: 'Capsule injoignable : WSL est arrêté. Démarre-la dans un terminal, puis Réessayer :',
    };

    const WELCOME_SUB =
        'Nyx chiffre toujours tes mots de passe, favoris et historique. Par défaut, la clé est gardée ' +
        'par ta session Windows : rien à retenir, mais toute personne ayant accès à ta session ouverte ' +
        'peut lire les mots de passe enregistrés (comme dans Chrome). Un mot de passe principal, ' +
        'optionnel, les protège aussi dans ce cas — mais il est irrécupérable si tu l\'oublies. ' +
        'Tu pourras le définir plus tard dans les Paramètres.';

    // Panneaux « mot de passe principal » (réglages). old : mot de passe
    // actuel demandé ; fresh : nouveau + confirmation demandés.
    const MASTER = {
        define: {
            title: 'Définir un mot de passe principal',
            sub: 'Il sera demandé à chaque lancement de Nyx et protège tes données même si quelqu\'un ' +
                'accède à ta session ouverte. Irrécupérable si oublié.',
            ok: 'Définir', old: false, fresh: true,
        },
        change: {
            title: 'Changer le mot de passe principal',
            sub: 'Saisis l\'actuel, puis le nouveau.',
            ok: 'Changer', old: true, fresh: true,
        },
        remove: {
            title: 'Retirer le mot de passe principal',
            sub: 'Nyx ouvrira le coffre sans rien demander, avec une clé gardée par ta session Windows. ' +
                'Toute personne ayant accès à ta session ouverte pourra lire les mots de passe enregistrés.',
            ok: 'Retirer', old: true, fresh: false,
        },
    };

    // Sauvegarde du coffre (réglages) : même panneau, phrase de passe.
    const BACKUP_WARN = 'Sans la phrase de passe, la sauvegarde est illisible : personne ne peut la récupérer.';
    const BACKUP = {
        export: {
            title: 'Exporter une sauvegarde chiffrée',
            sub: 'Choisis une phrase de passe (12 caractères au moins), puis où enregistrer le fichier. ' + BACKUP_WARN,
            ok: 'Chiffrer et enregistrer…', old: false, fresh: true,
        },
        restore: {
            title: 'Restaurer une sauvegarde',
            sub: 'Phrase de passe de la sauvegarde. Les données sont fusionnées : ce qui est plus récent ici est conservé. ' +
                BACKUP_WARN,
            ok: 'Restaurer', old: true, fresh: false,
        },
    };

    // (Re)dessine l'écran du coffre ; `fresh` = vient d'apparaître.
    function renderLock(fresh) {
        if (!overlay || !LOCK_KINDS.includes(overlay.kind)) {
            lock.hidden = true;
            defining = false;
            clearSecrets();
            return;
        }
        lock.hidden = false;
        const kind = overlay.kind;
        const welcome = kind === 'welcome';
        const unlock = kind === 'unlock';
        const importing = kind === 'capsule';
        const m = kind === 'master' ? (MASTER[overlay.mode] || MASTER.define)
            : kind === 'backup' ? (BACKUP[overlay.mode] || BACKUP.restore) : null;
        const capsule = overlay.capsule;
        const found = capsule === 'found';
        if (fresh && welcome) defining = false;

        $('lock-title').textContent = welcome ? 'Bienvenue dans Nyx'
            : unlock ? 'Coffre Nyx verrouillé'
                : importing ? 'Importer depuis la capsule Nyx (Linux)' : m.title;
        $('lock-sub').textContent = welcome ? WELCOME_SUB
            : unlock ? String(overlay.notice || '') ||
                'Saisis ton mot de passe principal pour déverrouiller mots de passe, favoris et historique.'
                : importing
                    ? 'Mots de passe, favoris, historique et réglages du coffre WSL. Le coffre source n\'est jamais modifié.'
                    : m.sub;

        passOld.hidden = !(m && m.old);
        passOld.placeholder = kind === 'backup' ? 'Phrase de passe de la sauvegarde' : 'Mot de passe principal actuel';
        pass.hidden = !(unlock || (welcome && defining) || (m && m.fresh));
        pass.placeholder = unlock ? 'Mot de passe principal'
            : kind === 'backup' ? 'Phrase de passe (12 caractères min.)' : 'Nouveau mot de passe (8 caractères min.)';
        confirm.hidden = !((welcome && defining) || (m && m.fresh));

        capsuleBox.hidden = !(welcome || importing);
        capsuleOpt.hidden = !(welcome && found);
        capsulePass.hidden = !found || (welcome && !capsuleImport.checked);
        capsulePass.placeholder = 'Passphrase de la capsule (vide = clé de la capsule)';
        capsuleMsg.textContent = CAPSULE_MSG[capsule] || '';
        capsuleMsg.hidden = !capsuleMsg.textContent;
        capsuleCmd.textContent = capsuleCommand;
        capsuleCmd.hidden = capsule !== 'unreachable';
        capsuleRetry.hidden = !(capsule === 'unreachable' || capsule === 'missing');

        // Bienvenue : « Plus tard » est l'action principale tant que le mot
        // de passe n'est pas demandé ; Entrée ne crée jamais un coffre
        // sans mot de passe pendant qu'on en tape un.
        lockOk.textContent = welcome ? (defining ? 'Créer avec ce mot de passe' : 'Plus tard')
            : unlock ? 'Déverrouiller' : importing ? 'Importer' : m.ok;
        lockOk.disabled = importing && !found;
        lockOk.classList.toggle('danger', Boolean(m) && overlay.mode === 'remove');
        lockAlt.hidden = !welcome;
        lockAlt.textContent = defining ? 'Plus tard' : 'Définir un mot de passe principal';
        lockCancel.textContent = welcome || unlock ? 'Quitter' : 'Annuler';
        lockError.textContent = String(overlay.error || '');

        if (fresh || overlay.error) {
            const first = [passOld, pass].find((el) => !el.hidden) || (importing ? capsulePass : lockOk);
            first.focus();
        }
    }

    // Compte à rebours de l'offre (l'expiration fait foi côté Rust).
    const pairTicking = () => Boolean(overlay) && overlay.kind === 'pairing' &&
        (overlay.stage === 'waiting' || overlay.stage === 'confirm');
    function tickPair() {
        if (!pairTicking()) {
            clearInterval(pairTimerId);
            pairTimerId = 0;
            return;
        }
        const left = Math.max(0, Math.round((Number(overlay.expiresAt) - Date.now()) / 1000));
        const m = Math.floor(left / 60);
        const s = String(left % 60).padStart(2, '0');
        pairTimer.textContent = left > 0 ? `Expire dans ${m}:${s}` : 'Délai dépassé';
    }

    // « 482193 » → « 482 193 » (lisible, comme sur le téléphone).
    const spaced = (code) => {
        const c = String(code || '');
        return c.length === 6 ? `${c.slice(0, 3)} ${c.slice(3)}` : c;
    };

    const PAIR_WAIT_SUB =
        'Sur le téléphone : Nyx › Paramètres › Appareils liés › « Associer à un ordinateur », ' +
        'puis scannez ce code. Les deux appareils doivent être sur le même Wi-Fi.';
    const FIREWALL_HINT =
        'Si Windows demande l\'accès réseau pour Nyx, choisissez « Autoriser » sur les réseaux privés.';
    const NOBODY_HINT =
        'Paramètres › Appareils liés › « Autoriser Nyx dans le pare-feu », et réseau Wi-Fi du PC en profil ' +
        '« Privé » (Paramètres Windows › Réseau et Internet › Wi-Fi › Propriétés › Type de profil réseau).';

    function renderPair(fresh) {
        const kind = overlay ? overlay.kind : '';
        const show = kind === 'pairing' || kind === 'revoke';
        pairBox.hidden = !show;
        if (!show) {
            clearInterval(pairTimerId);
            pairTimerId = 0;
            pairQr.removeAttribute('src');
            return;
        }
        let title = '';
        let sub = '';
        let ok = '';
        let cancel = 'Annuler';
        let hint = '';
        const stage = overlay.stage;
        const waiting = kind === 'pairing' && stage === 'waiting';
        const confirming = kind === 'pairing' && stage === 'confirm';
        pairOk.classList.toggle('danger', kind === 'revoke');
        const done = kind === 'pairing' && stage === 'done';
        const failed = done && Boolean(overlay.error);
        pairBox.classList.toggle('paired', done && !failed);
        if (kind === 'revoke') {
            title = `Retirer « ${String(overlay.name)} » ?`;
            sub = 'Cet appareil ne pourra plus se synchroniser. Ce qu\'il possède déjà reste sur lui : ' +
                's\'il a été perdu ou volé, changez vos mots de passe importants.';
            ok = 'Retirer';
        } else if (stage === 'starting') {
            title = 'Ajouter un téléphone';
            sub = 'Un instant…';
        } else if (waiting) {
            title = 'Ajouter un téléphone';
            sub = PAIR_WAIT_SUB;
            hint = FIREWALL_HINT;
        } else if (confirming) {
            // Saisie du code : le handshake est fait, le téléphone pose la
            // même question au même moment ; c'est lui qui confirme.
            title = 'Vérifiez le code';
            sub = 'Vérifiez que le téléphone affiche :';
            hint = `« ${String(overlay.device)} » demande à rejoindre vos appareils. Répondez sur le téléphone ; ` +
                's\'il affiche un autre code, annulez.';
        } else if (done) {
            title = failed ? 'Appairage non terminé' : 'Associé ✓';
            sub = failed ? '' : `« ${String(overlay.device)} » fait maintenant partie de vos appareils liés. ` +
                'Il se synchronise avec ce PC dès qu\'il est sur le même Wi-Fi.';
            hint = failed && overlay.nobodyCame ? NOBODY_HINT : '';
            ok = 'Fermer';
            cancel = '';
        }
        $('pair-title').textContent = title;
        $('pair-sub').textContent = sub;
        pairHint.textContent = hint;
        pairHint.hidden = !hint;
        if (waiting && overlay.qr) {
            pairQr.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(String(overlay.qr));
        }
        pairQr.hidden = !waiting;
        const manual = waiting && Boolean(overlay.manualCode);
        pairManual.hidden = !manual;
        pairManualCode.textContent = manual ? spaced(overlay.manualCode) : '';
        const addrs = waiting && Array.isArray(overlay.addrs) ? overlay.addrs.map(String) : [];
        pairAddr.textContent = addrs.length ? `Adresse de ce PC : ${addrs.join(' · ')}` : '';
        pairAddr.hidden = !addrs.length;
        pairTimer.hidden = !pairTicking();
        pairCode.textContent = confirming ? spaced(overlay.code) : '';
        pairCode.hidden = !confirming;
        $('pair-error').textContent = String(overlay.error || '');
        pairOk.textContent = ok;
        pairOk.hidden = !ok;
        pairCancel.textContent = cancel;
        pairCancel.hidden = !cancel;
        if (pairTicking() && !pairTimerId) pairTimerId = setInterval(tickPair, 1000);
        tickPair();
        if (fresh) (ok ? pairOk : pairCancel).focus();
    }

    // Bandeau de mise à jour : état décidé par Rust (src/update.rs).
    const updateBox = $('update');
    const updateText = $('update-text');
    const updateBar = $('update-bar');
    const updateFill = $('update-fill');
    const updateOk = $('update-ok');
    const updateLater = $('update-later');
    let updateStage = '';

    function renderUpdate(u) {
        updateBox.hidden = !u;
        updateStage = u ? String(u.stage) : '';
        if (!u) return;
        const v = String(u.version);
        const pct = Math.max(0, Math.min(100, Number(u.percent) || 0));
        const failed = updateStage === 'failed';
        updateText.classList.toggle('error', failed);
        updateText.textContent =
            updateStage === 'downloading' ? `Téléchargement de Nyx ${v}… ${pct} %`
                : updateStage === 'ready' ? `Nyx ${v} est prêt (vérifié).`
                    : failed ? `Mise à jour vers Nyx ${v} impossible : ${String(u.error || '')}`
                        : `Nyx ${v} est disponible`;
        updateText.title = updateText.textContent;
        updateBar.hidden = updateStage !== 'downloading';
        updateFill.style.width = pct + '%';
        updateOk.hidden = updateStage === 'downloading';
        updateOk.textContent = updateStage === 'ready' ? 'Redémarrer pour mettre à jour'
            : failed ? 'Réessayer' : 'Mettre à jour';
        updateLater.hidden = updateStage === 'downloading';
    }

    updateOk.addEventListener('click', () => {
        if (updateStage === 'ready') send('update', { action: 'restart' });
        else if (updateStage === 'available' || updateStage === 'failed') send('update', { action: 'install' });
    });
    updateLater.addEventListener('click', () => send('update', { action: 'later' }));

    // Import des mots de passe (CSV de Chrome ou Brave) : état décidé par
    // Rust (src/pw_import.rs). Aucun identifiant ni mot de passe n'arrive ici.
    const pwBox = $('pwimp');
    const pwOk = $('pwimp-ok');
    const pwAlt = $('pwimp-alt');
    const pwClose = $('pwimp-close');
    const pwBar = $('pwimp-bar');
    const PW_WARN = 'Ce fichier contient tous vos mots de passe en clair : n\'importe quelle personne ou ' +
        'appli qui y accède peut les lire. Nous vous recommandons vivement de le supprimer maintenant.';
    let pwOkAction = '';
    let pwAltAction = '';

    function renderPwImport(fresh) {
        const show = Boolean(overlay) && overlay.kind === 'passwordImport';
        pwBox.hidden = !show;
        if (!show) return;
        const stage = String(overlay.stage);
        const v = overlay.view || {};
        const n = (x) => Number(x) || 0;
        const running = stage === 'running';
        const done = stage === 'done';
        const confirming = stage === 'confirmDelete';
        let title = 'Importer des mots de passe';
        let sub = '';
        pwOkAction = '';
        pwAltAction = '';
        let ok = '';
        let alt = '';
        let close = 'Fermer';
        if (stage === 'choose') {
            sub = 'Les navigateurs chiffrent leurs mots de passe : exportez-les en fichier CSV, puis ' +
                'choisissez ce fichier. Les identifiants déjà enregistrés dans Nyx ne sont jamais remplacés.';
            ok = 'Choisir le fichier…';
            pwOkAction = 'pick';
            close = 'Annuler';
        } else if (running) {
            title = 'Import en cours…';
            sub = String(v.file || '');
            close = '';
            alt = 'Annuler';
            pwAltAction = 'cancel';
        } else if (done) {
            title = v.cancelled ? 'Import interrompu' : 'Import terminé';
            sub = v.cancelled ? 'Les mots de passe déjà ajoutés sont conservés ; relancer l\'import ne crée aucun doublon.'
                : String(v.file || '');
            if (!v.deleted) {
                ok = 'Supprimer le fichier';
                pwOkAction = 'delete';
            }
            alt = 'Importer un autre fichier';
            pwAltAction = 'pick';
            close = 'Terminé';
        } else if (confirming) {
            title = 'Supprimer le fichier exporté ?';
            sub = `« ${String(v.file || '')} » sera supprimé définitivement (il ne passe pas par la Corbeille).`;
            ok = 'Supprimer';
            pwOkAction = 'deleteConfirmed';
            close = 'Retour';
        }
        $('pwimp-title').textContent = title;
        $('pwimp-sub').textContent = sub;
        $('pwimp-sub').hidden = !sub;
        $('pwimp-steps').hidden = stage !== 'choose';

        $('pwimp-progress').hidden = !running;
        const pct = Math.max(0, Math.min(100, n(v.perMille) / 10));
        $('pwimp-fill').style.width = pct + '%';
        pwBar.setAttribute('aria-valuenow', String(Math.round(pct)));
        $('pwimp-count').textContent = `${n(v.done)} sur ${n(v.total)} · ${n(v.imported)} importés` +
            (n(v.duplicates) ? ` · ${n(v.duplicates)} déjà présents` : '');

        $('pwimp-summary').hidden = !done;
        $('pwimp-imported').textContent = String(n(v.imported));
        $('pwimp-duplicates').textContent = String(n(v.duplicates));
        $('pwimp-conflicts').textContent = String(n(v.conflicts));
        $('pwimp-invalid').textContent = String(n(v.invalid));
        const hosts = Array.isArray(v.conflictHosts) ? v.conflictHosts.map(String) : [];
        const more = n(v.conflictMore);
        $('pwimp-hosts').textContent = done && hosts.length
            ? `Autre mot de passe déjà enregistré pour : ${hosts.join(', ')}${more ? ` et ${more} autre(s)` : ''}.`
            : '';
        $('pwimp-hosts').hidden = !(done && hosts.length);

        const warn = $('pwimp-warn');
        warn.textContent = v.deleted ? 'Fichier exporté supprimé.' : PW_WARN;
        warn.hidden = !(done || confirming);

        $('pwimp-error').textContent = String(overlay.error || '');
        pwOk.textContent = ok;
        pwOk.hidden = !ok;
        pwOk.classList.toggle('danger', pwOkAction === 'delete' || pwOkAction === 'deleteConfirmed');
        pwAlt.textContent = alt;
        pwAlt.hidden = !alt;
        pwClose.textContent = close;
        pwClose.hidden = !close;
        if (fresh) (ok ? pwOk : alt ? pwAlt : pwClose).focus();
    }

    pwOk.addEventListener('click', () => pwOkAction && send('pwImport', { action: pwOkAction }));
    pwAlt.addEventListener('click', () => pwAltAction && send('pwImport', { action: pwAltAction }));
    pwClose.addEventListener('click', () => {
        if (overlay && overlay.kind === 'passwordImport' && overlay.stage === 'confirmDelete') {
            send('pwImport', { action: 'back' });
        } else {
            send('closeOverlay');
        }
    });
    pwBox.addEventListener('keydown', (e) => {
        if (e.key !== 'Escape' || !overlay) return;
        if (overlay.stage === 'running') send('pwImport', { action: 'cancel' });
        else pwClose.click();
    });

    function createVault(master) {
        const extra = master ? { passphrase: pass.value, confirm: confirm.value } : {};
        send('create', Object.assign({
            master,
            importCapsule: overlay.capsule === 'found' && capsuleImport.checked,
            capsulePassphrase: capsulePass.value,
        }, extra));
    }

    // Menu ⋮ : entrées décidées par Rust (src/menu.rs), rendues ici.
    const more = $('more');
    const menu = $('menu');
    let menuOpen = false;

    function menuButton(e, text, extraClass) {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'menu-item' + (extraClass ? ' ' + extraClass : '');
        b.setAttribute('role', 'menuitem');
        b.dataset.cmd = String(e.cmd);
        b.textContent = text;
        b.disabled = !e.enabled;
        b.addEventListener('click', () => send('menuItem', { item: String(e.cmd) }));
        return b;
    }

    function renderMenu(m) {
        const wasOpen = menuOpen;
        const focused = document.activeElement && menu.contains(document.activeElement)
            ? document.activeElement.dataset.cmd : '';
        menuOpen = Boolean(m);
        more.setAttribute('aria-expanded', String(menuOpen));
        menu.hidden = !menuOpen;
        if (!menuOpen) {
            menu.replaceChildren();
            if (wasOpen && menu.contains(document.activeElement)) more.focus();
            return;
        }
        // Groupe « Onglets » (privé, rouvrir, vue des onglets) puis séparateur.
        const group = (m.tabs || []).map((e) => menuButton(e, String(e.label)));
        if (group.length) {
            const gsep = document.createElement('div');
            gsep.className = 'menu-sep';
            gsep.setAttribute('role', 'separator');
            group.push(gsep);
        }
        const rows = group.concat((m.items || []).map((e) => menuButton(e, String(e.label))));
        const zoom = document.createElement('div');
        zoom.className = 'menu-row';
        zoom.setAttribute('role', 'group');
        zoom.setAttribute('aria-label', 'Zoom');
        const label = document.createElement('span');
        label.className = 'label';
        label.textContent = 'Zoom';
        const [out, reset, inn] = m.zoom || [];
        const value = menuButton(reset, `${Number(m.zoomPercent)} %`, 'zoom-value');
        value.title = 'Rétablir 100 %';
        const minus = menuButton(out, '−');
        minus.title = 'Zoom arrière';
        const plus = menuButton(inn, '+');
        plus.title = 'Zoom avant';
        zoom.append(label, minus, value, plus);
        const sep = document.createElement('div');
        sep.className = 'menu-sep';
        sep.setAttribute('role', 'separator');
        const footer = (m.footer || []).map((e) =>
            menuButton(e, String(e.label), e.cmd === 'update' ? 'menu-update' : ''));
        menu.replaceChildren(...rows, zoom, sep, ...footer);
        const again = focused && menu.querySelector(`[data-cmd="${focused}"]:not(:disabled)`);
        if (again) again.focus();
        else if (!wasOpen || focused) {
            const first = menu.querySelector('.menu-item:not(:disabled)');
            if (first) first.focus();
        }
    }

    const closeMenu = () => { if (menuOpen) send('menu', { open: false }); };
    more.addEventListener('click', () => send('menu', { open: !menuOpen }));
    more.addEventListener('keydown', (e) => {
        if (e.key === 'ArrowDown' && !menuOpen) {
            e.preventDefault();
            send('menu', { open: true });
        }
    });
    menu.addEventListener('keydown', (e) => {
        const items = Array.from(menu.querySelectorAll('.menu-item:not(:disabled)'));
        const i = items.indexOf(document.activeElement);
        let next = null;
        if (e.key === 'ArrowDown') next = items[(i + 1) % items.length];
        else if (e.key === 'ArrowUp') next = items[(i - 1 + items.length) % items.length];
        else if (e.key === 'Home') next = items[0];
        else if (e.key === 'End') next = items[items.length - 1];
        else if (e.key === 'Escape' || e.key === 'Tab') {
            e.preventDefault();
            more.focus();
            closeMenu();
            return;
        }
        if (next) {
            e.preventDefault();
            next.focus();
        }
    });
    document.addEventListener('mousedown', (e) => {
        if (menuOpen && !menu.contains(e.target) && !more.contains(e.target)) closeMenu();
    });
    // Clic dans la page (hors de la WebView du chrome) : le chrome perd le focus.
    window.addEventListener('blur', closeMenu);

    // Menu du clic droit dans une page : entrées et position décidées par
    // Rust (src/ctxmenu.rs), même style que le menu ⋮.
    const ctx = $('ctx');
    let ctxId = 0;
    function renderCtx(c) {
        const id = c ? Number(c.id) : 0;
        if (id === ctxId) return;
        ctxId = id;
        ctx.hidden = !c;
        if (!c) {
            ctx.replaceChildren();
            return;
        }
        ctx.style.left = `${Number(c.x)}px`;
        ctx.style.top = `${Number(c.y)}px`;
        const rows = [];
        for (const e of c.items || []) {
            if (e.sep) {
                const sep = document.createElement('div');
                sep.className = 'menu-sep';
                sep.setAttribute('role', 'separator');
                rows.push(sep);
            }
            const b = document.createElement('button');
            b.type = 'button';
            b.className = 'menu-item';
            b.setAttribute('role', 'menuitem');
            b.dataset.cmd = String(e.cmd);
            b.textContent = String(e.label);
            b.disabled = !e.enabled;
            b.addEventListener('click', () => send('ctxItem', { id, item: String(e.cmd) }));
            rows.push(b);
        }
        ctx.replaceChildren(...rows);
        const first = ctx.querySelector('.menu-item:not(:disabled)');
        if (first) first.focus({ preventScroll: true });
    }
    const closeCtx = () => { if (ctxId) send('ctxClose'); };
    ctx.addEventListener('keydown', (e) => {
        const items = Array.from(ctx.querySelectorAll('.menu-item:not(:disabled)'));
        const i = items.indexOf(document.activeElement);
        let next = null;
        if (e.key === 'ArrowDown') next = items[(i + 1) % items.length];
        else if (e.key === 'ArrowUp') next = items[(i - 1 + items.length) % items.length];
        else if (e.key === 'Home') next = items[0];
        else if (e.key === 'End') next = items[items.length - 1];
        else if (e.key === 'Escape' || e.key === 'Tab') {
            e.preventDefault();
            closeCtx();
            return;
        }
        if (next) {
            e.preventDefault();
            next.focus();
        }
    });
    document.addEventListener('mousedown', (e) => {
        if (ctxId && !ctx.contains(e.target)) closeCtx();
    });
    // Clic dans la page (hors de la WebView du chrome) : le chrome perd le focus.
    window.addEventListener('blur', closeCtx);

    // Recherche dans la page : barre de Nyx (src/app/recherche.rs), la
    // recherche est celle du moteur ; résultats rendus par Rust.
    const find = $('find');
    const findInput = $('find-input');
    const findCount = $('find-count');
    let findId = 0;
    let findTimer = 0;
    function renderFind(f) {
        find.hidden = !f;
        if (!f) {
            findId = 0;
            clearTimeout(findTimer);
            return;
        }
        if (f.id !== findId) {
            findId = f.id;
            findInput.focus();
            findInput.select();
        }
        const count = Number(f.count) || 0;
        const active = Number(f.active) || 0;
        findCount.textContent = !f.searched || !findInput.value ? ''
            : count === 0 ? 'Aucun résultat' : `${Math.min(Math.max(active, 1), count)} sur ${count}`;
        find.classList.toggle('none', Boolean(f.searched) && findInput.value !== '' && count === 0);
    }
    findInput.addEventListener('input', () => {
        clearTimeout(findTimer);
        findTimer = setTimeout(() => send('find', { text: findInput.value }), 120);
    });
    findInput.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') {
            e.preventDefault();
            clearTimeout(findTimer);
            send('findStep', { forward: !e.shiftKey });
        } else if (e.key === 'Escape') {
            e.preventDefault();
            send('findClose');
        }
    });
    $('find-prev').addEventListener('click', () => send('findStep', { forward: false }));
    $('find-next').addEventListener('click', () => send('findStep', { forward: true }));
    $('find-close').addEventListener('click', () => send('findClose'));

    // Question sous la barre : libellés et champ de saisie donnés par Rust
    // (`prompt()` d'une page : champ ; alerte : un seul bouton ;
    // identifiant demandé par un site : identifiant + mot de passe, ce
    // dernier envoyé à Rust puis effacé aussitôt).
    const promptInput = $('prompt-input');
    const promptPass = $('prompt-pass');
    function renderPrompt(p) {
        const fresh = Boolean(p) && p.id !== promptId;
        promptId = p ? p.id : 0;
        prompt.hidden = !p;
        const text = p ? String(p.text) : '';
        $('prompt-text').textContent = text;
        $('prompt-text').title = text;
        $('prompt-yes').textContent = p && p.yes ? String(p.yes) : 'Oui';
        $('prompt-no').textContent = p && p.no ? String(p.no) : 'Non';
        $('prompt-no').hidden = Boolean(p) && !p.no;
        const asks = Boolean(p) && typeof p.input === 'string';
        promptInput.hidden = !asks;
        if (fresh && asks) {
            promptInput.value = p.input;
            promptInput.focus();
            promptInput.select();
        }
        if (!asks) promptInput.value = '';
        const login = asks && Boolean(p.login);
        promptInput.placeholder = login ? 'Identifiant' : '';
        promptInput.setAttribute('aria-label', login ? 'Identifiant' : 'Réponse');
        promptInput.autocomplete = login ? 'username' : 'off';
        promptPass.hidden = !login;
        if (!login || fresh) promptPass.value = '';
    }
    const answer = (yes) => {
        if (!promptId) return;
        const extra = yes && !promptInput.hidden ? { value: promptInput.value } : {};
        if (yes && !promptPass.hidden) extra.secret = promptPass.value;
        promptPass.value = '';
        send('promptAnswer', Object.assign({ id: promptId, yes }, extra));
    };

    window.nyx = Object.freeze({
        update(s) {
            if (!s || !Array.isArray(s.tabs)) return;
            tabs.replaceChildren(...s.tabs.map(tabElement));
            shownUrl = String(s.url || '');
            if (document.activeElement !== url) url.value = shownUrl;
            back.disabled = !s.canGoBack;
            forward.disabled = !s.canGoForward;
            setLoading(Boolean(s.loading));

            star.disabled = !s.canBookmark;
            star.classList.toggle('on', Boolean(s.bookmarked));
            star.textContent = s.bookmarked ? '★' : '☆';
            star.title = s.bookmarked ? 'Retirer des favoris' : 'Ajouter aux favoris';
            star.setAttribute('aria-pressed', String(Boolean(s.bookmarked)));

            renderPrompt(s.prompt || null);

            const fresh = Boolean(s.overlay) &&
                (!overlay || overlay.kind !== s.overlay.kind || overlay.mode !== s.overlay.mode ||
                    overlay.stage !== s.overlay.stage);
            overlay = s.overlay || null;
            capsuleCommand = String(s.capsuleCmd || '');
            renderLock(fresh);
            renderPair(fresh);
            renderPwImport(fresh);
            renderMenu(s.menu || null);
            renderCtx(s.ctx || null);
            renderFind(s.find || null);
            renderUpdate(s.update || null);
            more.classList.toggle('has-update', Boolean(s.hasUpdate));
            more.setAttribute('aria-label', s.hasUpdate ? "Plus d'options — mise à jour disponible" : "Plus d'options");
            // Onglets : teinte privée, vue des onglets (onglets.js).
            if (window.nyxOnglets) window.nyxOnglets.state(s);
            // NyxGuard : bouclier de la barre d'adresse (bouclier.js).
            if (window.nyxBouclier) window.nyxBouclier.state(s);
            // Importer depuis un autre navigateur (import.js).
            if (window.nyxImport) window.nyxImport.state(s);
            // Animation d'ouverture au démarrage (ouverture.js).
            if (window.nyxOuverture) window.nyxOuverture.state(s);
        },
        // Petite info : bulle de Nyx (messages.js).
        toast(text) {
            if (window.nyxMessages) window.nyxMessages.toast({ text: String(text) });
        },
        focusUrl() {
            url.focus();
            url.select();
        },
    });

    $('go').addEventListener('submit', (e) => {
        e.preventDefault();
        const text = url.value.trim();
        if (!text) return;
        send('navigate', { text });
        url.blur();
    });
    url.addEventListener('focus', () => url.select());
    url.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') {
            url.value = shownUrl;
            url.blur();
        }
    });
    url.addEventListener('blur', () => {
        if (!url.value.trim()) url.value = shownUrl;
    });

    back.addEventListener('click', () => send('back'));
    forward.addEventListener('click', () => send('forward'));
    reload.addEventListener('click', () => send(loading ? 'stop' : 'reload'));
    $('home').addEventListener('click', () => send('home'));
    $('newtab').addEventListener('click', () => send('newTab'));
    $('downloads').addEventListener('click', () => send('downloads'));
    star.addEventListener('click', () => send('toggleBookmark'));
    document.querySelectorAll('[data-open]').forEach((btn) =>
        btn.addEventListener('click', () => send('navigate', { text: btn.dataset.open })));

    $('prompt-yes').addEventListener('click', () => answer(true));
    $('prompt-no').addEventListener('click', () => answer(false));
    for (const field of [promptInput, promptPass]) {
        field.addEventListener('keydown', (e) => {
            if (e.key === 'Enter') { e.preventDefault(); answer(true); }
            else if (e.key === 'Escape') { e.preventDefault(); answer(false); }
        });
    }

    $('lock-form').addEventListener('submit', (e) => {
        e.preventDefault();
        if (!overlay) return;
        lockError.textContent = '';
        const kind = overlay.kind;
        if (kind === 'welcome') {
            createVault(defining);
        } else if (kind === 'unlock') {
            send('unlock', { passphrase: pass.value });
        } else if (kind === 'capsule') {
            send('importCapsule', { passphrase: capsulePass.value });
        } else if (kind === 'master' && overlay.mode === 'define') {
            send('setMaster', { passphrase: pass.value, confirm: confirm.value });
        } else if (kind === 'master' && overlay.mode === 'change') {
            send('changeMaster', { old: passOld.value, passphrase: pass.value, confirm: confirm.value });
        } else if (kind === 'backup' && overlay.mode === 'export') {
            send('backupPassphrase', { passphrase: pass.value, confirm: confirm.value });
        } else if (kind === 'backup') {
            send('backupPassphrase', { passphrase: passOld.value });
        } else if (kind === 'master' && overlay.mode === 'remove') {
            send('removeMaster', { passphrase: passOld.value });
        }
        clearSecrets();
    });
    lockAlt.addEventListener('click', () => {
        if (!overlay || overlay.kind !== 'welcome') return;
        if (!defining) {
            defining = true;
            renderLock(false);
            pass.focus();
        } else {
            lockError.textContent = '';
            createVault(false);
            clearSecrets();
        }
    });
    const lockedScreen = () => Boolean(overlay) && (overlay.kind === 'welcome' || overlay.kind === 'unlock');
    lockCancel.addEventListener('click', () => send(lockedScreen() ? 'quit' : 'closeOverlay'));
    capsuleRetry.addEventListener('click', () => send('retryCapsule'));
    capsuleImport.addEventListener('change', () => renderLock(false));
    lock.addEventListener('keydown', (e) => {
        if (e.key === 'Escape' && overlay && !lockedScreen()) send('closeOverlay');
    });

    pairOk.addEventListener('click', () => {
        if (!overlay) return;
        if (overlay.kind === 'revoke') send('confirmRevoke', { id: String(overlay.id) });
        else send('closeOverlay');
    });
    // Annuler (à toute étape) : fermer le panneau annule l'appairage côté Rust.
    pairCancel.addEventListener('click', () => send('closeOverlay'));
    pairBox.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') pairCancel.click();
    });

    document.addEventListener('contextmenu', (e) => {
        if (e.target !== url && !(e.target instanceof HTMLInputElement)) e.preventDefault();
    });

    send('ready');
})();
