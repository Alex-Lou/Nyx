// Adresses — pont mince partagé Windows (WebView2) et Android (WebView),
// injecté dans le cadre principal des pages https. AUCUNE décision ici :
// le script décrit les champs du formulaire touché (autocomplete, nom, id,
// libellé, type) et les poste à Nyx ; Rust (nyx_core::address_autofill)
// reconnaît un formulaire d'adresse, Nyx propose « Remplir avec : … » et
// ne remplit qu'après un appui de l'utilisateur, via `__nyxAddr.fill`.
//
// Portée : document principal et cadres de MÊME origine (un cadre d'une
// autre origine est inaccessible par construction). À l'envoi d'un
// formulaire, ses valeurs sont postées pour proposer « Enregistrer cette
// adresse ? » — rien n'est enregistré sans « Oui ».
(function () {
    if (window.top !== window || window.__nyxAddr) return;
    var MAX_FIELDS = 40;
    var current = null; // { root, els }
    var lastPost = 0;
    var lastRoot = null;

    function post(msg) {
        var json = JSON.stringify(msg);
        if (window.chrome && window.chrome.webview) {
            window.chrome.webview.postMessage(json);
        } else if (window.nyx_address && typeof window.nyx_address.postMessage === 'function') {
            window.nyx_address.postMessage(json);
        }
    }

    function visible(el) {
        return !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
    }

    function fillable(el) {
        if (!el || !el.tagName) return false;
        var tag = el.tagName;
        if (tag === 'SELECT' || tag === 'TEXTAREA') return true;
        if (tag !== 'INPUT') return false;
        var t = (el.type || 'text').toLowerCase();
        return t === 'text' || t === 'email' || t === 'tel' || t === 'number' || t === '';
    }

    function text(s, max) {
        return String(s || '').replace(/\s+/g, ' ').trim().slice(0, max);
    }

    function labelOf(el) {
        var l = el.getAttribute('aria-label') || '';
        if (!l && el.labels && el.labels.length) l = el.labels[0].textContent;
        if (!l && el.id) {
            try {
                var f = el.ownerDocument.querySelector('label[for="' + CSS.escape(el.id) + '"]');
                if (f) l = f.textContent;
            } catch (_) {}
        }
        if (!l) l = el.getAttribute('placeholder') || '';
        return text(l, 80);
    }

    function rootOf(el) {
        return el.form || (el.closest && el.closest('form')) || el.ownerDocument.body;
    }

    function fieldsOf(root) {
        return Array.prototype.filter.call(
            root.querySelectorAll('input, select, textarea'),
            function (el) { return fillable(el) && !el.disabled && !el.readOnly && visible(el); }
        ).slice(0, MAX_FIELDS);
    }

    function describe(el, withValue) {
        var d = {
            ac: text(el.getAttribute('autocomplete'), 60),
            name: text(el.getAttribute('name'), 60),
            id: text(el.id, 60),
            label: labelOf(el),
            type: el.tagName === 'INPUT' ? (el.type || 'text').toLowerCase() : el.tagName.toLowerCase()
        };
        if (withValue) {
            var v = el.tagName === 'SELECT' && el.selectedIndex >= 0
                ? el.options[el.selectedIndex].text : el.value;
            d.value = String(v || '').slice(0, 512);
        }
        return d;
    }

    function onFocus(e) {
        var el = e.target;
        if (!fillable(el)) return;
        var root = rootOf(el);
        var now = Date.now();
        // Une suggestion par formulaire (pas à chaque champ), 15 s au moins
        // entre deux pour le même formulaire.
        if (root === lastRoot && now - lastPost < 15000) return;
        var els = fieldsOf(root);
        if (els.length === 0) return;
        current = { root: root, els: els };
        lastRoot = root;
        lastPost = now;
        post({ nyx: 'address', kind: 'focus', focus: els.indexOf(el), fields: els.map(function (x) { return describe(x, false); }) });
    }

    var submitted = [];
    function onSubmit(form) {
        if (!form || submitted.indexOf(form) >= 0) return;
        var els = fieldsOf(form);
        if (els.length < 2) return;
        submitted.push(form);
        post({ nyx: 'address', kind: 'submit', fields: els.map(function (x) { return describe(x, true); }) });
    }

    function setValue(el, v) {
        if (el.tagName === 'SELECT') {
            var low = v.toLowerCase();
            for (var i = 0; i < el.options.length; i++) {
                var o = el.options[i];
                if (o.value.toLowerCase() === low || text(o.text, 200).toLowerCase() === low) {
                    el.selectedIndex = i;
                    break;
                }
            }
        } else {
            var proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
            Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, v);
        }
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
    }

    // Remplissage demandé par Nyx après un appui de l'utilisateur. `items` :
    // [indice, name, id, valeur] ; un champ qui a changé entre-temps
    // (autre name/id) est laissé tel quel.
    function fill(origin, items) {
        if (location.origin !== origin || !current) return;
        items.forEach(function (it) {
            var el = current.els[it[0]];
            if (!el || !el.isConnected) return;
            if (text(el.getAttribute('name'), 60) !== it[1] || text(el.id, 60) !== it[2]) return;
            setValue(el, String(it[3]));
        });
    }

    function watch(doc) {
        doc.addEventListener('focusin', onFocus, true);
        doc.addEventListener('submit', function (e) { onSubmit(e.target); }, true);
        doc.addEventListener('click', function (e) {
            var b = e.target && e.target.closest ? e.target.closest('button, input[type="submit"]') : null;
            if (b && b.form && (b.type || '').toLowerCase() === 'submit') onSubmit(b.form);
        }, true);
    }

    // Cadres de même origine : accessibles (sinon `contentDocument` est nul
    // ou lève une exception) et vérifiés.
    function watchFrame(f) {
        try {
            var d = f.contentDocument;
            if (d && f.contentWindow.location.origin === location.origin && !d.__nyxAddrWatched) {
                d.__nyxAddrWatched = true;
                watch(d);
            }
        } catch (_) {}
    }

    Object.defineProperty(window, '__nyxAddr', { value: Object.freeze({ fill: fill }), configurable: false, writable: false });
    watch(document);
    // Injecté à la création du document (Windows) ou en fin de chargement
    // (Android) : cadres relevés maintenant et une fois le DOM prêt.
    function scanFrames() {
        Array.prototype.forEach.call(document.querySelectorAll('iframe'), function (f) {
            if (f.__nyxAddrSeen) return;
            f.__nyxAddrSeen = true;
            watchFrame(f);
            f.addEventListener('load', function () { watchFrame(f); });
        });
    }
    scanFrames();
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', scanFrames);
})();
