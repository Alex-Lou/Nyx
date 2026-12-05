// Chrome Nyx (Windows) — animation d'ouverture au démarrage : la scène
// choisie (assets/splash/splash.js, servi à /splash.js) jouée dans un
// calque plein écran (#ouverture), pendant que Nyx a agrandi le chrome à
// toute la fenêtre et l'a passé devant les onglets (src/app/splash.rs).
//
// État reçu de Rust (`splash` de l'état du chrome) :
//   « eclipse » / « constellation » / « maree » : jouer (une seule fois) ;
//   « fin » : Nyx est prêt, fondu tout de suite ;
//   rien : animation terminée.
// La scène dure 1,8 s puis s'efface en 0,3 s ; un clic ou une touche
// l'efface aussitôt. À la fin, contexte WebGL rendu, calque vidé, et
// `splashDone` rend au chrome sa hauteur. Animations réduites : image
// finale, brièvement. Chargé AVANT chrome.js, qui appelle
// `nyxOuverture.state(état)`.
'use strict';
(() => {
    const layer = document.getElementById('ouverture');
    const send = (cmd) => {
        if (window.ipc) window.ipc.postMessage(JSON.stringify({ cmd }));
    };
    const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
    /** Image finale tenue (animations réduites), en ms. */
    const STILL_HOLD = 900;
    let started = false;
    let done = false;
    let run = null;

    function end() {
        if (done) return;
        done = true;
        run = null;
        layer.hidden = true;
        layer.replaceChildren();
        removeEventListener('keydown', skip, true);
        send('splashDone');
    }

    function skip() {
        if (run) run.finish();
    }

    function start(choice) {
        started = true;
        if (!window.NyxSplash || !layer) {
            end();
            return;
        }
        layer.hidden = false;
        run = window.NyxSplash.play(layer, {
            choice,
            reduce,
            onShown: () => setTimeout(skip, reduce ? STILL_HOLD : 0),
            onEnd: end,
        });
        layer.addEventListener('click', skip, { once: true });
        addEventListener('keydown', skip, true);
    }

    window.nyxOuverture = Object.freeze({
        state(s) {
            const v = s && s.splash ? String(s.splash) : '';
            if (!started) {
                if (v === 'fin') {
                    // Nyx prêt avant même le début de la scène : rien à jouer.
                    started = true;
                    end();
                } else if (v) {
                    start(v);
                }
                return;
            }
            if (!done && v !== 'eclipse' && v !== 'constellation' && v !== 'maree') skip();
        },
    });
})();
