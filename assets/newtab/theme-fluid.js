/* Nyx — Nouvel onglet : thèmes « Nébuleuse » et « Ciel » (fluide WebGL)
 * Moteur d'origine déplacé tel quel depuis newtab.html (rendu identique) ;
 * seul le branchement au registre (NyxNT.register) est nouveau. */
(function () {
    'use strict';
    const NT = window.NyxNT;
    const { reduce, parseColor, mixCol } = NT;

    // ── Constantes d'interaction — réglage du sillage Kelvin + ripples.
    // Pousse ces valeurs pour ajuster la sensation sans toucher au shader.
    const TUNING = {
        // ── CHAMP FLUIDE (simulé côté CPU, advecté & dissipé) ──
        // La souris injecte de la vélocité qui PERSISTE, tourbillonne
        // (vorticité) et se dissipe — comme remuer un vrai liquide.
        // Plus de cône en V analytique : le sillage émerge de la physique.
        fieldScale: 1.8,   // plage de décodage de la vélocité (warp)
        fieldWarp:  0.95,  // amplitude du drag du motif par le fluide
        force:      0.85,  // force d'injection souris (cellules/frame)
        inkInject:  9.0,   // encre injectée ∝ vitesse souris
    };
    const FORCE = TUNING.force, INK_INJECT = TUNING.inkInject;
    // Helper : format un float en littéral GLSL valide (toFixed garantit le `.`).
    const F = n => n.toFixed(4);

    // ── 3 ambiances : flux + accent token. La palette est DÉRIVÉE des tokens CSS Nyx
    //    (--nyx-bg, --nyx-nebula, --nyx-aurora, --nyx-star) → cohérence avec le reste de l'UI.
    const AMB = {
        // stars = densité du champ d'étoiles net, detail = grain fin pleine résolution.
        nebula: { speed: .075, warp: 4.2, vbias: .0, stars: .35, detail: .16, accent: '--nyx-nebula', fb: '#9d6ef7', pal: null, glow: null },
        aurora: { speed: .060, warp: 3.0, vbias: .7, stars: .50, detail: .10, accent: '--nyx-aurora', fb: '#4af2c8', pal: null, glow: null },
        sky:    { speed: .035, warp: 2.3, vbias: .0, stars: 1.0, detail: .08, accent: '--nyx-star',   fb: '#c8d6ff', pal: null, glow: null },
    };
    let mode = 'nebula', A = AMB.nebula;

    function rebuildPalettes() {
        const cs = getComputedStyle(document.documentElement);
        const bg = parseColor(cs.getPropertyValue('--nyx-bg').trim() || '#05070b');
        for (const k of Object.keys(AMB)) {
            const a = AMB[k];
            const accent = parseColor(cs.getPropertyValue(a.accent).trim() || a.fb);
            // p0 = fond profond, p1/p2 = transitions, p3 = accent saturé.
            a.pal = [bg, mixCol(bg, accent, 0.18), mixCol(bg, accent, 0.55), mixCol(bg, accent, 0.92)];
            a.glow = accent;
        }
        A = AMB[mode] || AMB.nebula;
    }
    rebuildPalettes();
    addEventListener('nyx-theme', () => { rebuildPalettes(); if (fluidCtl) fluidCtl.kick(); });

    // Mouse : position brute + lerpée. Vélocité lerpée pour moduler la force du "doigt".
    let rawMx = .5, rawMy = .5, mx = .5, my = .5;
    let prevRawMx = .5, prevRawMy = .5, mvel = 0, mvdx = 0, mvdy = 0;
    // Champ fluide : instance + texture GPU + position souris frame précédente.
    let fluid = null, ftex = null, injPrevX = .5, injPrevY = .5;
    // Wordmark shine : 0..1, lerpé sur la distance souris ↔ centre du mot.
    let shine = 0, lastShine = -1, wordCx = 0, wordCy = 0, wordReach = 360;
    function measureWord() {
        const el = document.querySelector('.wordmark');
        if (!el) return;
        const r = el.getBoundingClientRect();
        wordCx = r.left + r.width * 0.5;
        wordCy = r.top  + r.height * 0.5;
        // Rayon d'influence : ~85% de la largeur du mot, jamais < 220px.
        wordReach = Math.max(r.width * 0.85, 220);
    }
    addEventListener('resize', measureWord);
    addEventListener('load', measureWord);
    queueMicrotask(measureWord);

    addEventListener('pointermove', e => { rawMx = e.clientX / innerWidth; rawMy = 1 - e.clientY / innerHeight; });
    // Tactile : le doigt « apparaît » sans trajet depuis la dernière position
    // → on recale l'origine du sillage, sinon un splat géant au premier contact.
    addEventListener('pointerdown', e => {
        rawMx = e.clientX / innerWidth; rawMy = 1 - e.clientY / innerHeight;
        if (e.pointerType !== 'mouse') { injPrevX = rawMx; injPrevY = rawMy; }
    });
    // Clic = impulsion radiale sortante dans le fluide (caillou dans l'eau).
    // No-op sauf si le moteur fluide est actif.
    function onCanvasDown(e) {
        if (fluid && fluidCtl && !document.hidden)
            fluid.clickSplat(e.clientX / innerWidth, 1 - e.clientY / innerHeight);
    }

    // ══════════════════════════ WebGL (fluide premium) ════════════════════

    // ══════════════════ Simulation fluide (champ de vélocité CPU) ══════════
    // Grille basse résolution advectée chaque frame (semi-Lagrangien) +
    // vorticité (tourbillons) + dissipation. Encodée en texture RGBA8
    // (RG=vélocité, B=encre) → échantillonnée par le shader pour traîner le
    // motif. Léger (~128x72), aucune extension float requise.
    function makeFluid(aspect) {
        const GH = 72;
        let GW = Math.min(140, Math.max(8, Math.round(GH * aspect)));
        const N = GW * GH;
        const vx = new Float32Array(N), vy = new Float32Array(N), ink = new Float32Array(N);
        const vx2 = new Float32Array(N), vy2 = new Float32Array(N), ink2 = new Float32Array(N);
        const curl = new Float32Array(N);
        const tex = new Uint8Array(N * 4);
        for (let i = 0; i < N; i++) tex[i * 4 + 3] = 255;
        const VMAX = 3.0, VISC = 0.984, INK_DECAY = 0.962, EPS = 0.32;
        // Activité : max(|v|, ink/0.6) ; > IDLE_EPS = visible après quantification.
        const IDLE_EPS = 0.006;
        let energy = 0;
        const idx = (x, y) => y * GW + x;
        const cl = (v, a, b) => (v < a ? a : v > b ? b : v);
        function sample(f, fx, fy) {
            fx = cl(fx, 0, GW - 1); fy = cl(fy, 0, GH - 1);
            const x0 = fx | 0, y0 = fy | 0;
            const x1 = x0 < GW - 1 ? x0 + 1 : x0, y1 = y0 < GH - 1 ? y0 + 1 : y0;
            const sx = fx - x0, sy = fy - y0;
            const a = f[idx(x0, y0)], b = f[idx(x1, y0)], c = f[idx(x0, y1)], d = f[idx(x1, y1)];
            return a * (1 - sx) * (1 - sy) + b * sx * (1 - sy) + c * (1 - sx) * sy + d * sx * sy;
        }
        function splat(nx, ny, fvx, fvy, fink, rad) {
            const cx = nx * (GW - 1), cy = ny * (GH - 1), r2 = rad * rad;
            const x0 = cl(Math.floor(cx - rad), 0, GW - 1), x1 = cl(Math.ceil(cx + rad), 0, GW - 1);
            const y0 = cl(Math.floor(cy - rad), 0, GH - 1), y1 = cl(Math.ceil(cy + rad), 0, GH - 1);
            for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) {
                const dx = x - cx, dy = y - cy, d2 = dx * dx + dy * dy;
                if (d2 > r2) continue;
                const g = Math.exp(-d2 / (r2 * 0.5 + 1e-3)), i = idx(x, y);
                vx[i] += fvx * g; vy[i] += fvy * g; ink[i] = Math.min(1.6, ink[i] + fink * g);
            }
            energy = 1;
        }
        function clickSplat(nx, ny) {
            const cx = nx * (GW - 1), cy = ny * (GH - 1), rad = 7, r2 = rad * rad;
            const x0 = cl(Math.floor(cx - rad), 0, GW - 1), x1 = cl(Math.ceil(cx + rad), 0, GW - 1);
            const y0 = cl(Math.floor(cy - rad), 0, GH - 1), y1 = cl(Math.ceil(cy + rad), 0, GH - 1);
            for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) {
                const dx = x - cx, dy = y - cy, d2 = dx * dx + dy * dy;
                if (d2 > r2 || d2 < 1e-3) continue;
                const d = Math.sqrt(d2), g = 1 - d / rad, i = idx(x, y);
                vx[i] += (dx / d) * g * 2.2; vy[i] += (dy / d) * g * 2.2;
                ink[i] = Math.min(1.6, ink[i] + g * 0.9);
            }
            energy = 1;
        }
        function step(dt) {
            dt = cl(dt, 0.2, 2.0);
            for (let y = 1; y < GH - 1; y++) for (let x = 1; x < GW - 1; x++)
                curl[idx(x, y)] = (vy[idx(x + 1, y)] - vy[idx(x - 1, y)]) - (vx[idx(x, y + 1)] - vx[idx(x, y - 1)]);
            for (let y = 1; y < GH - 1; y++) for (let x = 1; x < GW - 1; x++) {
                const i = idx(x, y);
                let gx = Math.abs(curl[idx(x + 1, y)]) - Math.abs(curl[idx(x - 1, y)]);
                let gy = Math.abs(curl[idx(x, y + 1)]) - Math.abs(curl[idx(x, y - 1)]);
                const len = Math.hypot(gx, gy) + 1e-5; gx /= len; gy /= len;
                const c = curl[i];
                vx[i] += EPS * dt * gy * c; vy[i] += EPS * dt * -gx * c;
            }
            let e = 0;
            for (let y = 0; y < GH; y++) for (let x = 0; x < GW; x++) {
                const i = idx(x, y);
                const px = x - dt * vx[i], py = y - dt * vy[i];
                const a = sample(vx, px, py) * VISC, b = sample(vy, px, py) * VISC, c = sample(ink, px, py) * INK_DECAY;
                vx2[i] = a; vy2[i] = b; ink2[i] = c;
                const m = Math.max(a < 0 ? -a : a, b < 0 ? -b : b, c / 0.6);
                if (m > e) e = m;
            }
            vx.set(vx2); vy.set(vy2); ink.set(ink2);
            // Sous le seuil de quantification RGBA8 : champ au repos → on le
            // remet à zéro (cette dernière frame est encore encodée/uploadée).
            if (e < IDLE_EPS) { vx.fill(0); vy.fill(0); ink.fill(0); e = 0; }
            energy = e;
        }
        function encode() {
            for (let i = 0; i < N; i++) {
                tex[i * 4]     = ((cl(vx[i] / VMAX, -1, 1) * 0.5 + 0.5) * 255) | 0;
                tex[i * 4 + 1] = ((cl(vy[i] / VMAX, -1, 1) * 0.5 + 0.5) * 255) | 0;
                tex[i * 4 + 2] = (cl(ink[i], 0, 1) * 255) | 0;
            }
            return tex;
        }
        return { GW, GH, splat, clickSplat, step, encode, get active() { return energy > 0; } };
    }

    // ══════════════════ Rendu WebGL en 2 passes ══════════════════════════
    // Le nuage (domain warping fbm) est BASSE fréquence : il est calculé dans
    // une petite texture (FBO, ~½ résolution) puis agrandi — invisible car le
    // signal est lisse. Tout ce qui doit être NET (étoiles, grain fin,
    // vignette, dither) est fait à pleine résolution dans une 2e passe très
    // légère. Le bruit vient d'une texture précalculée (1 lecture au lieu de
    // 4 hash) → ~10× moins de calcul par pixel qu'un fbm procédural.
    // Fonction (hoistée) et non const : initGL() est appelé plus haut dans le fichier.
    function shaderSources() {
    const NOISE_SIZE = 256;
    const GLSL_NOISE = `
uniform sampler2D u_noise;
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.0-2.0*f);
 return texture2D(u_noise,(i+f+0.5)/${F(NOISE_SIZE)}).x;}`;

    const FS_SCENE = `precision highp float;
uniform vec2 u_res;uniform float u_time;
uniform sampler2D u_field;
uniform vec3 u_p0,u_p1,u_p2,u_p3,u_glow;uniform float u_warp,u_vbias,u_speed;
const float FIELD_SCALE=${F(TUNING.fieldScale)};
const float FIELD_WARP=${F(TUNING.fieldWarp)};
${GLSL_NOISE}
const mat2 ROT=mat2(1.6,1.2,-1.2,1.6);
float fbm(vec2 p){float v=0.,a=.5;for(int i=0;i<4;i++){v+=a*noise(p);p=ROT*p;a*=.5;}return v;}
void main(){
 vec2 uv=gl_FragCoord.xy/u_res;
 vec2 p=uv*vec2(u_res.x/u_res.y,1.0)*2.4;
 float t=u_time*u_speed;
 vec4 fld=texture2D(u_field,uv);
 p+=(fld.rg-0.5)*FIELD_SCALE*FIELD_WARP;
 float ink=fld.b;
 vec2 q=vec2(fbm(p+vec2(0.,t)),fbm(p+vec2(5.2,1.3)-vec2(0.,t*(1.0+u_vbias))));
 vec2 r=vec2(fbm(p+u_warp*q+vec2(1.7,9.2)+t*0.5),fbm(p+u_warp*q+vec2(8.3,2.8)-t*0.5));
 float f=fbm(p+u_warp*r);
 vec3 col=mix(u_p0,u_p1,smoothstep(0.0,0.6,f));
 col=mix(col,u_p2,smoothstep(0.35,0.9,r.x));
 col=mix(col,u_p3,smoothstep(0.55,1.0,q.y)*0.5);
 col+=u_glow*pow(max(f,0.0),3.0)*0.07;
 col+=u_glow*ink*0.55+u_p3*ink*ink*0.35;
 gl_FragColor=vec4(col,1.0);
}`;

    const FS_OUT = `precision highp float;
uniform sampler2D u_scene,u_field;
uniform vec2 u_res;uniform float u_time,u_dpr,u_stars,u_detail;uniform vec3 u_glow;
const float FIELD_SCALE=${F(TUNING.fieldScale)};
${GLSL_NOISE}
float h12(vec2 p){vec3 q=fract(p.xyx*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
vec2 h22(vec2 p){vec3 q=fract(p.xyx*vec3(.1031,.1030,.0973));q+=dot(q,q.yzx+33.33);return fract((q.xx+q.yz)*q.zy);}
// Une étoile max par cellule (taille en px CSS) : nette quelle que soit la
// résolution du nuage. dens = probabilité qu'une cellule en contienne une.
float stars(vec2 px,float cell,float dens,float size){
 vec2 id=floor(px/cell),f=fract(px/cell);
 float h=h12(id);
 if(h>dens)return 0.;
 vec2 d=(f-(0.15+0.7*h22(id+7.0)))*cell/size;
 float tw=0.7+0.3*sin(u_time*(0.8+2.5*h)+h*60.0);
 return exp(-dot(d,d)*2.0)*tw*(0.35+0.65*fract(h*17.0));
}
void main(){
 vec2 uv=gl_FragCoord.xy/u_res;
 vec3 col=texture2D(u_scene,uv).rgb;
 vec2 vel=(texture2D(u_field,uv).rg-0.5)*FIELD_SCALE;
 vec2 px=gl_FragCoord.xy/u_dpr;
 // Grain fin pleine résolution, dosé par la luminance (les noirs restent purs).
 float lum=dot(col,vec3(0.299,0.587,0.114));
 col*=1.0+u_detail*(noise(px*0.11+vel*6.0+u_time*0.15)-0.5)*smoothstep(0.02,0.25,lum);
 if(u_stars>0.0){
  vec2 sp=px+vel*5.0;
  float s=stars(sp,9.0,u_stars*0.10,0.8)*0.55+stars(sp+113.0,31.0,u_stars*0.45,1.3);
  col+=mix(vec3(1.0),u_glow,0.3)*s;
 }
 float d=distance(uv,vec2(0.5));
 col*=mix(0.80,1.12,smoothstep(0.0,0.85,d));
 col*=1.0-0.32*d*d;
 // Dither IGN (Jimenez 2014) : supprime le banding 8 bits sans grain visible.
 col+=(fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(0.06711056,0.00583715))))-0.5)/255.0;
 gl_FragColor=vec4(col,1.0);
}`;

    return { FS_SCENE, FS_OUT };
    }

    function initGL() {
        try {
            const vs = 'attribute vec2 a;void main(){gl_Position=vec4(a,0.,1.);}';
            const { FS_SCENE, FS_OUT } = shaderSources();
            const scene = link(vs, FS_SCENE), out = link(vs, FS_OUT);
            if (!scene || !out) return false;

            const buf = own(gl.createBuffer(), 'Buffer');
            gl.bindBuffer(gl.ARRAY_BUFFER, buf);
            gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
            for (const p of [scene, out]) {
                const loc = gl.getAttribLocation(p, 'a');
                gl.enableVertexAttribArray(loc);
                gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
            }
            const U = (p, names) => Object.fromEntries(names.map(n => [n, gl.getUniformLocation(p, 'u_' + n)]));
            GLU = {
                scene, out,
                s: U(scene, ['res', 'time', 'field', 'noise', 'p0', 'p1', 'p2', 'p3', 'glow', 'warp', 'vbias', 'speed']),
                o: U(out, ['res', 'time', 'dpr', 'stars', 'detail', 'glow', 'scene', 'field', 'noise']),
                fbo: own(gl.createFramebuffer(), 'Framebuffer'), sceneTex: null, fw: 0, fh: 0,
            };

            // Unités fixes : 0 = bruit, 1 = champ fluide, 2 = nuage (FBO).
            gl.activeTexture(gl.TEXTURE0);
            const ntex = texture(gl.REPEAT);
            const N = 256, rnd = new Uint8Array(N * N * 4);
            for (let i = 0; i < rnd.length; i++) rnd[i] = (Math.random() * 256) | 0;
            gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, N, N, 0, gl.RGBA, gl.UNSIGNED_BYTE, rnd);

            gl.activeTexture(gl.TEXTURE1);
            fluid = makeFluid(innerWidth / Math.max(1, innerHeight));
            ftex = texture(gl.CLAMP_TO_EDGE);
            gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, fluid.GW, fluid.GH, 0, gl.RGBA, gl.UNSIGNED_BYTE, fluid.encode());

            gl.activeTexture(gl.TEXTURE2);
            GLU.sceneTex = texture(gl.CLAMP_TO_EDGE);

            gl.useProgram(scene);
            gl.uniform1i(GLU.s.noise, 0); gl.uniform1i(GLU.s.field, 1);
            gl.useProgram(out);
            gl.uniform1i(GLU.o.noise, 0); gl.uniform1i(GLU.o.field, 1); gl.uniform1i(GLU.o.scene, 2);
            return resizeScene(64, 36);
        } catch (e) { fluid = null; return false; }
    }

    // Texture LINEAR sur l'unité active.
    function texture(wrap) {
        const t = own(gl.createTexture(), 'Texture');
        gl.bindTexture(gl.TEXTURE_2D, t);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap);
        return t;
    }

    // (Ré)alloue le FBO du nuage — seulement quand sa taille change.
    function resizeScene(w, h) {
        if (w === GLU.fw && h === GLU.fh) return true;
        gl.activeTexture(gl.TEXTURE2);
        gl.bindTexture(gl.TEXTURE_2D, GLU.sceneTex);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
        gl.bindFramebuffer(gl.FRAMEBUFFER, GLU.fbo);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, GLU.sceneTex, 0);
        const ok = gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE;
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        GLU.fw = w; GLU.fh = h;
        return ok;
    }

    function link(vsrc, fsrc) {
        // Log explicite des erreurs compile/link → utile F12 quand WebGL
        // failover Canvas-2D (= 'animation pas visible' côté user).
        const c = (type, src) => {
            const s = gl.createShader(type);
            gl.shaderSource(s, src);
            gl.compileShader(s);
            if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
                console.error('[Nyx][shader compile]',
                    type === gl.VERTEX_SHADER ? 'vertex' : 'fragment',
                    gl.getShaderInfoLog(s));
                gl.deleteShader(s);
                return null;
            }
            return s;
        };
        const v = c(gl.VERTEX_SHADER, vsrc), f = c(gl.FRAGMENT_SHADER, fsrc);
        if (!v || !f) { if (v) gl.deleteShader(v); if (f) gl.deleteShader(f); return null; }
        const p = own(gl.createProgram(), 'Program');
        gl.attachShader(p, v); gl.attachShader(p, f); gl.linkProgram(p);
        // Shaders inutiles une fois le programme lié : rendus tout de suite.
        gl.detachShader(p, v); gl.detachShader(p, f); gl.deleteShader(v); gl.deleteShader(f);
        if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
            console.error('[Nyx][shader link]', gl.getProgramInfoLog(p));
            return null;
        }
        return p;
    }

    // Logique par frame hors GPU : fluide (CPU) + brillance du wordmark.
    function update(now, dt) {
        const lerp = Math.min(1, dt * 0.004);
        mx += (rawMx - mx) * lerp;
        my += (rawMy - my) * lerp;

        // Le déplacement réel de la souris devient une force dans le champ.
        if (fluid) {
            const idx_ = rawMx - injPrevX, idy_ = rawMy - injPrevY;
            const sp = Math.hypot(idx_, idy_);
            if (sp > 0.0008) {
                fluid.splat(rawMx, rawMy,
                    idx_ * fluid.GW * FORCE, idy_ * fluid.GH * FORCE,
                    Math.min(0.9, sp * INK_INJECT), 5.0);
            }
            injPrevX = rawMx; injPrevY = rawMy;
            // Champ au repos : ni step, ni encode, ni upload.
            if (fluid.active) {
                fluid.step(Math.max(0.2, Math.min(2.0, dt / 16.67)));
                gl.activeTexture(gl.TEXTURE1);
                gl.bindTexture(gl.TEXTURE_2D, ftex);
                gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, fluid.GW, fluid.GH, gl.RGBA, gl.UNSIGNED_BYTE, fluid.encode());
            }
        }

        const csx = rawMx * innerWidth, csy = (1 - rawMy) * innerHeight;
        const wdist = Math.hypot(csx - wordCx, csy - wordCy);
        const tIn = wordReach * 0.20, tOut = wordReach * 1.00;
        let st = (wdist - tIn) / (tOut - tIn);
        st = st < 0 ? 0 : st > 1 ? 1 : st;
        const distShine = 1 - st * st * (3 - 2 * st);
        const breathe = 0.08 + 0.06 * Math.sin(now * 0.0009);
        const target = Math.max(breathe, distShine);
        shine += (target - shine) * Math.min(1, dt * 0.006);
        if (Math.abs(shine - lastShine) > 0.003) {
            lastShine = shine;
            document.documentElement.style.setProperty('--nyx-shine', shine.toFixed(3));
        }
    }

    function draw(now) {
        const t = (now * 0.001) % 3600;          // borne : précision float stable
        const s = GLU.s, o = GLU.o;

        gl.bindFramebuffer(gl.FRAMEBUFFER, GLU.fbo);
        gl.viewport(0, 0, GLU.fw, GLU.fh);
        gl.useProgram(GLU.scene);
        gl.uniform2f(s.res, GLU.fw, GLU.fh);
        gl.uniform1f(s.time, t);
        gl.uniform3fv(s.p0, A.pal[0]); gl.uniform3fv(s.p1, A.pal[1]);
        gl.uniform3fv(s.p2, A.pal[2]); gl.uniform3fv(s.p3, A.pal[3]);
        gl.uniform3fv(s.glow, A.glow);
        gl.uniform1f(s.warp, A.warp); gl.uniform1f(s.vbias, A.vbias); gl.uniform1f(s.speed, A.speed);
        gl.drawArrays(gl.TRIANGLES, 0, 3);

        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        gl.viewport(0, 0, canvas.width, canvas.height);
        gl.useProgram(GLU.out);
        gl.uniform2f(o.res, canvas.width, canvas.height);
        gl.uniform1f(o.time, t);
        gl.uniform1f(o.dpr, canvas.width / Math.max(1, innerWidth));
        gl.uniform1f(o.stars, A.stars);
        gl.uniform1f(o.detail, A.detail);
        gl.uniform3fv(o.glow, A.glow);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    function runGL() {
        // Paliers : on baisse d'abord la résolution du NUAGE (lisse, donc
        // invisible), puis la CADENCE (30 i/s régulières plutôt que 60 i/s
        // irrégulières), la netteté de sortie en tout dernier. Hystérésis
        // large → jamais d'oscillation (source de saccades).
        const LEVELS = [
            { scene: .5,  out: 1,   every: 1 },
            { scene: .36, out: 1,   every: 1 },
            { scene: .3,  out: .8,  every: 1 },
            { scene: .36, out: 1,   every: 2 },
            { scene: .3,  out: .8,  every: 2 },
            { scene: .25, out: .65, every: 2 },
        ];
        const FRAME_MS = 1000 / 60, WINDOW_MS = 1500, FAST_WINDOWS = 4;
        let level = 0, acc = 0, frames = 0, fastStreak = 0, warm = true, last = 0, tick = 0;
        let running = true, _raf = 0;

        function sizeFor() {
            const L = LEVELS[level];
            const dpr = Math.min(window.devicePixelRatio || 1, 1.5) * L.out;
            const w = Math.max(2, Math.round(innerWidth * dpr)), h = Math.max(2, Math.round(innerHeight * dpr));
            if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
            resizeScene(Math.max(2, Math.round(innerWidth * L.scene)), Math.max(2, Math.round(innerHeight * L.scene)));
        }
        // dt = intervalle entre deux frames RENDUES ; budget = cadence visée.
        function govern(dt) {
            acc += dt; frames++;
            if (acc < WINDOW_MS) return;
            const avg = acc / frames, budget = FRAME_MS * LEVELS[level].every;
            acc = 0; frames = 0;
            if (warm) { warm = false; return; }          // 1re fenêtre = chargement
            if (avg > budget * 1.4 && level < LEVELS.length - 1) { level++; fastStreak = 0; }
            else if (avg < budget * 1.1) {
                if (++fastStreak >= FAST_WINDOWS && level > 0) { level--; fastStreak = 0; }
            } else fastStreak = 0;
        }
        function frame(now) {
            _raf = 0;
            if (!running) return;
            if (!document.hidden) _raf = requestAnimationFrame(frame);
            if (tick++ % LEVELS[level].every) return;   // cadence divisée
            const dt = last ? now - last : FRAME_MS * LEVELS[level].every; last = now;
            govern(dt);
            sizeFor();
            update(now, dt);
            draw(now);
        }
        // Boucle UNIQUE, idempotente. Onglet caché → on ne planifie rien ;
        // le visibilitychange global appelle kick().
        function schedule() {
            if (_raf || !running || document.hidden) return;
            last = 0; acc = 0; frames = 0; warm = true; tick = 0;
            injPrevX = rawMx; injPrevY = rawMy;   // pas de splat parasite au retour
            _raf = requestAnimationFrame(frame);
        }
        function drawStatic() { sizeFor(); update(12000, 16); draw(12000); }
        if (reduce) { drawStatic(); running = false; }
        else schedule();
        return {
            pause() {
                running = false;
                if (_raf) { cancelAnimationFrame(_raf); _raf = 0; }
            },
            resume() {
                if (running) return;
                running = true;
                if (reduce) { drawStatic(); running = false; }
                else schedule();
            },
            kick() { schedule(); },
        };
    }

    // ══════════════════ Fallback Canvas-2D (léger, si pas de WebGL) ════════
    function runCanvas2D() {
        const ctx = canvas.getContext('2d');
        let W, H, parts = [];
        let running = true, _raf = 0, _rz = 0, listening = false;
        function resize() { W = canvas.width = innerWidth; H = canvas.height = innerHeight; }
        function seed() { parts = []; const n = Math.min(90, (innerWidth * innerHeight / 18000) | 0);
            for (let i = 0; i < n; i++) parts.push({ x: Math.random() * W, y: Math.random() * H,
                z: .4 + Math.random() * .6, r: 1 + Math.random() * 2, tw: Math.random() * 6.28 }); }
        // Resize nommé, retiré à la pause, débouncé par rAF.
        function onResize() {
            if (_rz) return;
            _rz = requestAnimationFrame(() => { _rz = 0; resize(); seed(); });
        }
        function listen(on) {
            if (on === listening) return;
            listening = on;
            if (on) addEventListener('resize', onResize);
            else { removeEventListener('resize', onResize); if (_rz) { cancelAnimationFrame(_rz); _rz = 0; } }
        }
        resize(); seed();
        let t = 0;
        function frame() {
            _raf = 0;
            if (!running) return;
            t += 0.005;
            const g = ctx.createLinearGradient(0, 0, 0, H);
            g.addColorStop(0, '#070a12'); g.addColorStop(1, '#05070b');
            ctx.fillStyle = g; ctx.fillRect(0, 0, W, H);
            ctx.globalCompositeOperation = 'lighter';
            const col = A.glow.map(c => (c * 255) | 0);
            for (const p of parts) {
                p.x += (0.1 + Math.sin(p.y * .004 + t) * .2) * p.z;
                p.y += Math.cos(p.x * .003 + t) * .05;
                if (p.x > W + 5) p.x = -5; if (p.x < -5) p.x = W + 5;
                if (p.y > H + 5) p.y = -5; if (p.y < -5) p.y = H + 5;
                const a = .25 + .35 * (0.5 + 0.5 * Math.sin(p.tw + t * 4));
                ctx.fillStyle = `rgba(${col[0]},${col[1]},${col[2]},${a})`;
                ctx.beginPath(); ctx.arc(p.x, p.y, p.r * p.z * 2, 0, 6.28); ctx.fill();
            }
            ctx.globalCompositeOperation = 'source-over';
            if (!document.hidden) _raf = requestAnimationFrame(frame);
        }
        function schedule() {
            if (_raf || !running || document.hidden) return;
            _raf = requestAnimationFrame(frame);
        }
        // Rendu statique reduce-motion : une frame, aucune boucle.
        function drawOnceStatic() {
            running = true; frame(); running = false;
            if (_raf) { cancelAnimationFrame(_raf); _raf = 0; }
        }
        if (reduce) drawOnceStatic();
        else { listen(true); schedule(); }
        return {
            pause() {
                running = false;
                if (_raf) { cancelAnimationFrame(_raf); _raf = 0; }
                listen(false);
            },
            resume() {
                if (running) return;
                if (reduce) { drawOnceStatic(); return; }
                running = true;
                resize(); seed();   // taille éventuellement changée pendant la pause
                listen(true);
                schedule();
            },
            kick() { schedule(); },
        };
    }

    // ══════════════════ Branchement au registre ══════════════════════════
    // Un moteur, deux thèmes (sous-ambiances du même fluide). Démarrage :
    // contexte WebGL partagé (NyxNT.gl) ; à défaut, ou si les shaders
    // échouent, repli Canvas-2D sur un canvas dédié. Arrêt : boucle coupée,
    // TOUTES les ressources GL rendues (programmes, tampon, textures, FBO),
    // champ fluide libéré.
    let gl = null, canvas = NT.glCanvas, GLU = null, fluidCtl = null, owned = [], fallbackCv = null;
    function own(o, kind) { owned.push([o, kind]); return o; }
    function freeGL() {
        if (gl && !gl.isContextLost()) for (const [o, kind] of owned) gl['delete' + kind](o);
        owned = []; GLU = null; fluid = null; ftex = null;
    }
    const engine = {
        start(id) {
            mode = AMB[id] ? id : 'nebula'; A = AMB[mode];
            if (fluidCtl) {                       // Nébuleuse ↔ Ciel : même moteur
                if (reduce) fluidCtl.resume();
                return;
            }
            gl = NT.gl();
            canvas = NT.glCanvas;
            if (gl && !NT.glLost && initGL()) {
                console.info('[Nyx] WebGL fluide actif');
                canvas.addEventListener('pointerdown', onCanvasDown);
                fluidCtl = runGL();
                return;
            }
            freeGL();
            console.warn('[Nyx] WebGL indisponible → fallback Canvas-2D (animation appauvrie). '
                + 'Cause = WebGL context creation OR shader compile/link. Voir errors plus haut.');
            // #fx porte (ou portera) le contexte WebGL partagé : canvas 2D à part.
            fallbackCv = document.createElement('canvas');
            fallbackCv.id = 'fx-2d'; fallbackCv.setAttribute('aria-hidden', 'true');
            fallbackCv.style.cssText = 'position:fixed;inset:0;z-index:0;width:100%;height:100%;display:block';
            NT.glCanvas.style.display = 'none';
            NT.glCanvas.after(fallbackCv);
            canvas = fallbackCv;
            fluidCtl = runCanvas2D();
        },
        stop() {
            if (fluidCtl) fluidCtl.pause();
            fluidCtl = null;
            NT.glCanvas.removeEventListener('pointerdown', onCanvasDown);
            freeGL();
            if (fallbackCv) { fallbackCv.width = fallbackCv.height = 0; fallbackCv.remove(); fallbackCv = null; }
            canvas = NT.glCanvas;
        },
        kick() { if (fluidCtl) fluidCtl.kick(); },
    };
    // Vignettes : nuage doux (Nébuleuse) / ciel étoilé (Ciel).
    const cloud = (g, s, c1, c2) => {
        for (const [x, y, r, c, a] of [[.35, .55, .5, c1, .5], [.68, .4, .42, c2, .4], [.5, .7, .35, c1, .3]]) {
            const gr = g.createRadialGradient(x * s, y * s, 0, x * s, y * s, r * s);
            gr.addColorStop(0, c(a)); gr.addColorStop(1, c(0));
            g.fillStyle = gr; g.fillRect(0, 0, s, s);
        }
    };
    const accent = (name, fb) => NT.parseColor(getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fb)
        .map(v => Math.round(v * 255));
    NT.register({ id: 'nebula', name: 'Nébuleuse', canvas: 'fx', engine,
        thumb(g, s, p) { const n = accent('--nyx-nebula', '#9d6ef7'), a = accent('--nyx-aurora', '#4af2c8');
            cloud(g, s, x => p.css(n, x), x => p.css(mixCol(n, a, .5).map(Math.round), x)); } });
    NT.register({ id: 'sky', name: 'Ciel', canvas: 'fx', engine,
        thumb(g, s, p) { const st = accent('--nyx-star', '#c8d6ff');
            cloud(g, s, x => p.css(st, x * .35), x => p.css(st, x * .25));
            let k = 7; const r = () => (k = k * 16807 % 2147483647) / 2147483647;
            for (let i = 0; i < 46; i++) { g.fillStyle = p.css(p.light ? p.text : st, .35 + r() * .6); const z = r() < .15 ? 2 : 1; g.fillRect(r() * s, r() * s, z, z); } } });
})();
