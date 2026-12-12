/* Nyx — Nouvel onglet : scène 3D commune (thèmes Flux, Sphère, Tesseract,
 * Géode, Topographie, Méduses, Système solaire).
 *
 * Une scène est un petit objet construit à chaque démarrage par
 * `create(S)` : build() (tampons, programmes via S.K), update(hold),
 * draw(), et facultativement drag(dx, dy), tap(x, y), enter(), leave().
 * Une scène peut aussi déclarer des `options` (pastilles du sélecteur,
 * cf. picker.js), transmises telles quelles au registre.
 * Le décor (fond dégradé bg→bg2, halo, rayons, horizon, étoiles) est
 * partagé. À l'arrêt, le kit GL rend TOUT (programmes, tampons) et la scène
 * est abandonnée (tableaux typés compris).
 *
 * S (runtime) : gl, K (kit), M (matrices), G (GLSL), C (couleurs résolues),
 * t, dt, W, H, dpr, portrait, phone, reduce, density (gouverneur, 0..1),
 * P (pointeur), ease(k), clamp, rnd, common(prog, fog), blendPoints(),
 * bgParams(o), orbitCam(...), count(n), status(s), label(...).
 */
(function () {
    'use strict';
    const NT = window.NyxNT;
    const reduce = NT.reduce, phone = NT.device.phone;
    const clamp = (v, a, b) => v < a ? a : v > b ? b : v;

    // Paliers : densité de pixels (× plafond appareil) puis nombre de particules.
    const LEVELS = [
        { res: 1, dens: 1 }, { res: .85, dens: 1 }, { res: .85, dens: .75 },
        { res: .7, dens: .6 }, { res: .6, dens: .45 }, { res: .5, dens: .35 },
    ];

    // ── Couleurs résolues (Float32Array), recalculées au changement de palette seulement ──
    const f3 = c => new Float32Array([c[0] / 255, c[1] / 255, c[2] / 255]);
    const mix3 = (A, B, k) => new Float32Array([A[0] + (B[0] - A[0]) * k, A[1] + (B[1] - A[1]) * k, A[2] + (B[2] - A[2]) * k]);
    const WHITE = new Float32Array([1, 1, 1]);
    function resolve(p) {
        const a = f3(p.a), b = f3(p.b), bg = f3(p.bg), bg2 = f3(p.bg2), leaf = f3(p.leaf), text = f3(p.text), hi = f3(p.spark);
        const mid = mix3(a, b, .5), light = p.light ? 1 : 0;
        return { a, b, hi, bg, bg2, mid, leaf, text, light,
            hi2: light ? mix3(mid, text, .25) : mix3(mid, WHITE, .3),
            shadow: light ? mix3(a, text, .2) : mix3(a, bg, .35),
            leafA: mix3(leaf, a, .25), leafB: mix3(leaf, b, .5), bDeep: mix3(b, light ? text : bg, .3),
            ink: light ? mix3(text, bg, .15) : mix3(hi, WHITE, .5) };
    }

    // ── Fond plein écran : dégradé bg→bg2, halo, rayons, horizon, étoiles, vignette, tramage ──
    const BG_VS = 'attribute vec2 aP; varying vec2 vP; void main(){ vP = aP; gl_Position = vec4(aP, .9999, 1.); }';
    const BG_FS = `
varying vec2 vP;
uniform vec3 uBg, uBg2, uGlowCol, uHorCol, uHi; uniform vec4 uGlow; uniform vec2 uGrad; uniform vec4 uFx;
uniform float uAsp, uT, uLight; uniform vec2 uStarOff;
float ign(vec2 p){ return fract(52.9829189 * fract(dot(p, vec2(.06711056, .00583715)))); }
float h21(vec2 p){ p = fract(p * vec2(.1031, .1030)); p += dot(p, p.yx + 33.33); return fract((p.x + p.y) * p.x); }
void main(){
  vec3 c = mix(uBg2, uBg, smoothstep(uGrad.x, uGrad.y, vP.y));
  vec2 d = (vP - uGlow.xy) * vec2(uAsp, 1.);
  float g = exp(-dot(d, d) / (uGlow.z * uGlow.z)) * uGlow.w;
  vec3 add = uGlowCol * g;
  if (uFx.x > 0.) {
    float a = atan(vP.x * uAsp - .25, 2.6 - vP.y);
    float r = (.5 + .5 * sin(a * 17. + uT * .11 + sin(a * 5. - uT * .17) * 1.8)) * (.5 + .5 * sin(a * 29. - uT * .07 + 1.3));
    add += uGlowCol * uFx.x * r * r * pow(smoothstep(-1.2, 1., vP.y), 2.); }
  if (uFx.y > 0.) {
    float dy = vP.y - uFx.z;
    add += uHorCol * uFx.y * (exp(-abs(dy) * 320.) + exp(-abs(dy) * 26.) * .22 + step(0., dy) * exp(-dy * 4.) * .08); }
  if (uFx.w > 0.) {
    vec2 q = gl_FragCoord.xy + uStarOff; vec2 cell = floor(q / 3.); float h = h21(cell);
    float s = step(.9955, h) * (.45 + .55 * sin(uT * 1.3 + h * 700.)) * smoothstep(.7, .25, length(fract(q / 3.) - .5));
    add += uHi * s * uFx.w * (1. - uLight) * smoothstep(uFx.z, uFx.z + .25, vP.y); }
  c = uLight > .5 ? mix(c, uGlowCol, clamp(length(add) * .45, 0., .5)) : c + add;
  vec2 v = vP * vec2(.8, .62); c *= 1. - dot(v, v) * (uLight > .5 ? .05 : .3);
  c += (ign(gl_FragCoord.xy) - .5) / 200.;
  gl_FragColor = vec4(c, 1.); }`;
    const bgParams = o => Object.assign({ glow: new Float32Array([0, 0, .8, 0]), glowRole: 'a', horRole: 'hi',
        grad: new Float32Array([-1, 1]), fx: new Float32Array(4), starOff: new Float32Array(2) }, o);

    // ── État du moteur (une seule scène vivante à la fois) ──
    let gl = null, K = null, S = null, scene = null, def = null, bg = null, gov = null, ptr = null;
    let raf = 0, running = false, last = 0, frames = 0;
    const cv = NT.glCanvas;
    let seed = 9;
    const rnd = () => (seed = seed * 16807 % 2147483647) / 2147483647;

    function makeRuntime() {
        const M = NT.mat();
        const deriv = !!gl.getExtension('OES_standard_derivatives');
        const R = {
            gl, K, M, G: NT.glsl(deriv), C: resolve(NT.pal), t: 0, dt: 0, W: 1, H: 1, dpr: 1, portrait: true,
            phone, reduce, density: 1, P: null, clamp, rnd, bgParams,
            ease: k => reduce ? 1 : 1 - Math.exp(-R.dt * k),
            count: n => Math.max(1, Math.round(n * R.density)),
            status: s => NT.ui.status(s),
            label: (n, s, x, y) => NT.ui.label(n, s, x, y),
            // Uniformes communs (matrices, temps, palette, brouillard).
            common(P, fog) {
                const u = K.use(P), C = R.C;
                if (u.uProj) gl.uniformMatrix4fv(u.uProj, false, M.proj);
                if (u.uView) gl.uniformMatrix4fv(u.uView, false, M.view);
                if (u.uT) gl.uniform1f(u.uT, R.t);
                if (u.uDpr) gl.uniform1f(u.uDpr, R.dpr);
                if (u.uLight) gl.uniform1f(u.uLight, C.light);
                if (u.uInk) gl.uniform1f(u.uInk, R.ink);
                if (u.uA) gl.uniform3fv(u.uA, C.a);
                if (u.uB) gl.uniform3fv(u.uB, C.b);
                if (u.uHi) gl.uniform3fv(u.uHi, C.hi);
                if (u.uBg) gl.uniform3fv(u.uBg, C.bg);
                if (u.uBg2) gl.uniform3fv(u.uBg2, C.bg2);
                if (u.uEye) gl.uniform3fv(u.uEye, M.eye);
                if (u.uFog && fog) gl.uniform3fv(u.uFog, fog);
                return u;
            },
            ink: 0,
            // Mélange : additif sur thème sombre, normal sur thème clair.
            blendPoints() {
                gl.enable(gl.BLEND);
                if (R.C.light) gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA); else gl.blendFunc(gl.SRC_ALPHA, gl.ONE);
            },
            // Caméra orbitale avec inertie (glisser = tourner).
            orbitCam(yaw, pitch, auto, pmin, pmax) {
                return { yaw, pitch, auto, vy: 0, vp: 0, pmin, pmax,
                    drag(dx, dy) { this.yaw += dx * .006; this.pitch = clamp(this.pitch + dy * .005, this.pmin, this.pmax); this.vy = dx * .3; this.vp = dy * .25; },
                    step() {
                        if (R.P.down) return;
                        this.yaw += (this.vy + (reduce ? 0 : this.auto)) * R.dt; this.pitch = clamp(this.pitch + this.vp * R.dt, this.pmin, this.pmax);
                        const k = Math.exp(-R.dt * 3); this.vy *= k; this.vp *= k;
                    } };
            },
        };
        return R;
    }

    function drawBg(b) {
        const C = S.C, u = K.use(bg.prog);
        gl.uniform3fv(u.uBg, C.bg); gl.uniform3fv(u.uBg2, C.bg2); gl.uniform3fv(u.uGlowCol, C[b.glowRole]);
        gl.uniform3fv(u.uHorCol, C[b.horRole]); gl.uniform3fv(u.uHi, C.ink);
        gl.uniform4fv(u.uGlow, b.glow); gl.uniform2fv(u.uGrad, b.grad); gl.uniform4fv(u.uFx, b.fx); gl.uniform2fv(u.uStarOff, b.starOff);
        gl.uniform1f(u.uAsp, S.W / S.H); gl.uniform1f(u.uT, S.t); gl.uniform1f(u.uLight, S.C.light);
        gl.disable(gl.DEPTH_TEST); gl.depthMask(false); gl.disable(gl.BLEND);
        K.draw(bg.prog, bg.mesh);
    }

    // Taille du canvas : seulement quand elle change (resize, palier).
    function size() {
        const L = gov.L;
        const dpr = Math.min(window.devicePixelRatio || 1, NT.device.dprCap) * L.res;
        const W = innerWidth, H = innerHeight;
        const w = Math.max(2, Math.round(W * dpr)), h = Math.max(2, Math.round(H * dpr));
        if (cv.width !== w || cv.height !== h) { cv.width = w; cv.height = h; }
        S.W = S.M.W = W; S.H = S.M.H = H; S.dpr = w / W; S.portrait = H > W; S.density = L.dens;
        // Sujet sous le bloc titre + recherche (en haut) : ~13 % plus bas en
        // portrait, ~6 % en paysage.
        S.M.lens = S.portrait ? .26 : .12;
        gl.viewport(0, 0, w, h);
    }

    function render() {
        size();
        scene.update(S.P.hold());
        gl.depthMask(true); gl.clearColor(0, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
        drawBg(scene.bg);
        scene.draw();
        S.ink = 0;
        frames++;
    }
    function frame(now) {
        raf = 0;
        if (!running) return;
        const step = last ? now - last : 1000 / 60;
        S.dt = reduce ? 0 : Math.min(.05, step / 1000); last = now; S.t += S.dt;
        if (!reduce) gov.sample(step);
        render();
        if (!reduce || S.P.down) schedule();
    }
    function schedule() {
        if (raf || !running || document.hidden) return;
        raf = requestAnimationFrame(frame);
    }
    function onResize() { if (running) { if (reduce) render(); else schedule(); } }
    function onPalette(p) {
        if (!running) return;
        S.C = resolve(p);
        if (reduce) render(); else schedule();
    }
    NT.onPalette(onPalette);

    function start(d) {
        gl = NT.gl();
        if (!gl || NT.glLost) throw new Error('WebGL indisponible');
        def = d;
        K = NT.glKit(gl);
        S = makeRuntime();
        gov = NT.governor(LEVELS, NT.startLevel(LEVELS.length));
        bg = { prog: K.program(BG_VS, S.G.FH + BG_FS) };
        bg.mesh = K.mesh([['aP', K.buffer(new Float32Array([-1, -1, 3, -1, -1, 3])), 2]], 3, gl.TRIANGLES);
        seed = d.seed || 9;
        scene = d.create(S);
        scene.build();
        ptr = NT.pointer(cv, {
            down() { schedule(); },
            move(dx, dy) { if (S.P.moved && scene.drag) scene.drag(dx, dy); if (reduce) render(); else schedule(); },
            up(P, tap) { if (tap && scene.tap) scene.tap(P.x, P.y); if (reduce) render(); else schedule(); },
        });
        S.P = ptr.P;
        if (scene.enter) scene.enter();
        running = true; last = 0; frames = 0;
        if (reduce) S.t = 7;
        addEventListener('resize', onResize);
        if (reduce) render(); else schedule();
    }
    function stop() {
        running = false;
        if (raf) { cancelAnimationFrame(raf); raf = 0; }
        removeEventListener('resize', onResize);
        if (ptr) { ptr.off(); ptr = null; }
        if (scene && scene.leave) { try { scene.leave(); } catch (_) { /* scène déjà défaite */ } }
        NT.ui.status(''); NT.ui.label(null);
        if (K) K.dispose();
        K = null; S = null; scene = null; bg = null; def = null; gov = null;
    }

    // Débogage / banc d'essai : palier courant, images rendues, objets GL vivants.
    NT.stage3d = { get level() { return gov ? gov.level : -1; }, get frames() { return frames; },
        get live() { return K ? K.live : 0; }, get scene() { return scene; }, get runtime() { return S; } };

    // Enregistre une scène 3D comme thème.
    NT.scene3d = function (d) {
        const engine = {
            start() { start(d); },
            stop() { if (def === d || running) stop(); },
            // Retour d'onglet caché : pas de « longue image » comptée par le gouverneur.
            kick() { if (!reduce && running && !raf) { last = 0; gov.reset(); schedule(); } },
        };
        NT.register({ id: d.id, name: d.name, canvas: 'fx', needsGL: true, isNew: true, hint: d.hint, thumb: d.thumb, options: d.options, engine });
    };
})();
