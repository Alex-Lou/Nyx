/* Nyx — Nouvel onglet : outils WebGL partagés par les scènes 3D.
 *
 * NyxNT.glKit(gl) : programmes (emplacements d'uniformes et d'attributs mis
 * en cache une fois), tampons, maillages, tracé — et SURTOUT le suivi de
 * tout ce qui est créé : kit.dispose() rend chaque programme et chaque
 * tampon au pilote. Les shaders sont détachés et supprimés dès l'édition de
 * liens (inutiles ensuite).
 * NyxNT.mat : matrices (tampons réutilisés, aucune allocation par image).
 * NyxNT.glsl(deriv) : morceaux de GLSL communs.
 */
(function () {
    'use strict';
    const NT = window.NyxNT;

    NT.glKit = function (gl) {
        let progs = [], bufs = [];
        function compile(type, src) {
            const s = gl.createShader(type);
            gl.shaderSource(s, src); gl.compileShader(s);
            if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) {
                const log = gl.getShaderInfoLog(s);
                gl.deleteShader(s);
                throw new Error('[Nyx][shader] ' + log + '\n' + src.slice(0, 160));
            }
            return s;
        }
        // Programme + cache des emplacements (p.u = uniformes, p.a = attributs).
        function program(vs, fs) {
            const v = compile(gl.VERTEX_SHADER, vs);
            let f;
            try { f = compile(gl.FRAGMENT_SHADER, fs); } catch (e) { gl.deleteShader(v); throw e; }
            const p = gl.createProgram();
            progs.push(p);
            gl.attachShader(p, v); gl.attachShader(p, f); gl.linkProgram(p);
            gl.detachShader(p, v); gl.detachShader(p, f); gl.deleteShader(v); gl.deleteShader(f);
            if (!gl.getProgramParameter(p, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error('[Nyx][link] ' + gl.getProgramInfoLog(p));
            const u = {}, a = {};
            for (let i = 0, n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) || 0; i < n; i++) {
                const k = gl.getActiveUniform(p, i).name.replace(/\[0\]$/, ''); u[k] = gl.getUniformLocation(p, k);
            }
            for (let i = 0, n = gl.getProgramParameter(p, gl.ACTIVE_ATTRIBUTES) || 0; i < n; i++) {
                const k = gl.getActiveAttrib(p, i).name; a[k] = gl.getAttribLocation(p, k);
            }
            return { p, u, a };
        }
        function buffer(data, target) {
            target = target || gl.ARRAY_BUFFER;
            const b = gl.createBuffer(); bufs.push(b);
            gl.bindBuffer(target, b); gl.bufferData(target, data, gl.STATIC_DRAW);
            return b;
        }
        // Maillage : attributs [nom, tampon, taille, stride, offset] (+ index facultatif).
        function mesh(attrs, n, mode, idx) {
            return { attrs, n, mode: mode === undefined ? gl.POINTS : mode, idx: idx ? buffer(idx, gl.ELEMENT_ARRAY_BUFFER) : null };
        }
        let cur = null;
        function use(P) { if (cur !== P) { gl.useProgram(P.p); cur = P; } return P.u; }
        // Tracé de [first, first + count) (défaut : tout) — le gouverneur réduit
        // le nombre de particules en passant un count plus petit.
        function draw(P, m, first, count) {
            const A = m.attrs;
            use(P);
            for (let i = 0; i < A.length; i++) {
                const loc = P.a[A[i][0]]; if (loc === undefined) continue;
                gl.bindBuffer(gl.ARRAY_BUFFER, A[i][1]); gl.enableVertexAttribArray(loc);
                gl.vertexAttribPointer(loc, A[i][2], gl.FLOAT, false, A[i][3] || 0, A[i][4] || 0);
            }
            const f = first || 0, c = count === undefined ? m.n - f : count;
            if (c > 0) {
                if (m.idx) { gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, m.idx); gl.drawElements(m.mode, c, gl.UNSIGNED_SHORT, f * 2); }
                else gl.drawArrays(m.mode, f, c);
            }
            for (let i = 0; i < A.length; i++) { const loc = P.a[A[i][0]]; if (loc !== undefined) gl.disableVertexAttribArray(loc); }
        }
        function dispose() {
            if (!gl.isContextLost()) {
                gl.useProgram(null);
                for (const p of progs) gl.deleteProgram(p);
                for (const b of bufs) gl.deleteBuffer(b);
            }
            progs = []; bufs = []; cur = null;
        }
        return { program, buffer, mesh, use, draw, dispose, get live() { return progs.length + bufs.length; } };
    };

    // ── Matrices : tampons réutilisés, aucune allocation par image ──
    // `size` = taille CSS de la vue (pour project()).
    NT.mat = function () {
        const M = { proj: new Float32Array(16), view: new Float32Array(16), vp: new Float32Array(16),
            eye: new Float32Array(3), scr: new Float32Array(3), W: 1, H: 1, lens: 0 };
        M.perspective = function (fov, asp, n, f) {
            const o = M.proj, t = 1 / Math.tan(fov / 2); o.fill(0);
            o[0] = t / asp; o[5] = t; o[10] = (f + n) / (n - f); o[11] = -1; o[14] = 2 * f * n / (n - f);
            // Décentrement optique vertical (M.lens, en unités NDC) : le sujet
            // de la scène descend sous le titre et la recherche, sans toucher
            // à la caméra ; project() en tient compte (même matrice).
            o[9] = M.lens;
        };
        // Caméra « lacet / tangage » autour de l'origine.
        M.viewYP = function (yaw, pitch, dist, dy) {
            const o = M.view, cy = Math.cos(yaw), sy = Math.sin(yaw), cp = Math.cos(pitch), sp = Math.sin(pitch);
            o[0] = cy; o[1] = sp * sy; o[2] = -cp * sy; o[3] = 0; o[4] = 0; o[5] = cp; o[6] = sp; o[7] = 0;
            o[8] = sy; o[9] = -sp * cy; o[10] = cp * cy; o[11] = 0; o[12] = 0; o[13] = -dy; o[14] = -dist; o[15] = 1;
            M.eye[0] = dy * o[1] + dist * o[2]; M.eye[1] = dy * o[5] + dist * o[6]; M.eye[2] = dy * o[9] + dist * o[10];
        };
        M.lookAt = function (ex, ey, ez, tx, ty, tz) {
            const o = M.view; let zx = ex - tx, zy = ey - ty, zz = ez - tz, l = Math.hypot(zx, zy, zz); zx /= l; zy /= l; zz /= l;
            let xx = zz, xz = -zx; l = Math.hypot(xx, xz) || 1; xx /= l; xz /= l;
            const yx = zy * xz, yy = zz * xx - zx * xz, yz = -zy * xx;
            o[0] = xx; o[1] = yx; o[2] = zx; o[3] = 0; o[4] = 0; o[5] = yy; o[6] = zy; o[7] = 0; o[8] = xz; o[9] = yz; o[10] = zz; o[11] = 0;
            o[12] = -(xx * ex + xz * ez); o[13] = -(yx * ex + yy * ey + yz * ez); o[14] = -(zx * ex + zy * ey + zz * ez); o[15] = 1;
            M.eye[0] = ex; M.eye[1] = ey; M.eye[2] = ez;
        };
        M.orbitLook = function (yaw, pitch, dist, tx, ty, tz) {
            const cp = Math.cos(pitch);
            M.lookAt(tx + dist * cp * Math.sin(yaw), ty + dist * Math.sin(pitch), tz + dist * cp * Math.cos(yaw), tx, ty, tz);
        };
        M.updateVP = function () {
            const a = M.proj, b = M.view, o = M.vp;
            for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++)
                o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
        };
        // Projection écran (px CSS) d'un point monde → M.scr = [x, y, w]. Après updateVP().
        M.project = function (x, y, z) {
            const m = M.vp, cx = m[0] * x + m[4] * y + m[8] * z + m[12], cy = m[1] * x + m[5] * y + m[9] * z + m[13],
                w = m[3] * x + m[7] * y + m[11] * z + m[15];
            M.scr[0] = (cx / w * .5 + .5) * M.W; M.scr[1] = (.5 - cy / w * .5) * M.H; M.scr[2] = w; return M.scr;
        };
        return M;
    };

    // ── GLSL commun ──
    NT.glsl = function (deriv) {
        const FH = `#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
`;
        const FHD = (deriv ? '#extension GL_OES_standard_derivatives : enable\n#define DERIV 1\n' : '') + FH;
        // Particules : sprite rond, cœur + halo. uInk (thèmes clairs, Méduses et
        // Système solaire) : mélange normal, cœur plus large et plus foncé pour
        // garder l'effet lumineux sans addition.
        const FRAG_PT = FH + `
varying vec3 vCol; varying float vA;
uniform float uLight, uInk;
void main(){ vec2 d = gl_PointCoord - .5; float r = dot(d, d);
  if (r > .25) discard;
  float core = exp(-r * 38.), halo = exp(-r * 9.);
  float ink = uInk * step(.5, uLight);
  core = mix(core, exp(-r * 22.), ink);
  float a = (core * (.9 + .1 * ink) + halo * (.35 + .15 * ink)) * vA;
  vec3 c = uLight > .5 ? vCol * (1. - core * .38 * ink) : vCol * (1. + core * .6);
  gl_FragColor = vec4(c, min(a, 1.)); }`;
        // Tête commune des vertex shaders de particules (uFog = début, pente, minimum du brouillard).
        const COMMON = `precision highp float;
uniform mat4 uProj, uView; uniform float uT, uDpr, uLight, uInk; uniform vec3 uA, uB, uHi, uFog;
varying vec3 vCol; varying float vA;
void emit(vec3 p, float sz, vec3 col, float a){
  vec4 v = uView * vec4(p, 1.); gl_Position = uProj * v;
  float persp = 4.2 / max(.4, -v.z);
  gl_PointSize = max(1.5, sz * uDpr * persp * 2.4 * (1. + .3 * uInk * step(.5, uLight)));
  float fog = clamp(1.25 - (-v.z - uFog.x) * uFog.y, uFog.z, 1.);
  vCol = col; vA = a * fog; }`;
        // Bruit 3D léger (fragment) pour surfaces de planètes, soleil.
        const NOISE3 = `
float h31(vec3 p){ p = fract(p * .3183099 + .1); p *= 17.; return fract(p.x * p.y * p.z * (p.x + p.y + p.z)); }
float n3(vec3 x){ vec3 i = floor(x), f = fract(x); f = f * f * (3. - 2. * f);
  return mix(mix(mix(h31(i), h31(i + vec3(1,0,0)), f.x), mix(h31(i + vec3(0,1,0)), h31(i + vec3(1,1,0)), f.x), f.y),
             mix(mix(h31(i + vec3(0,0,1)), h31(i + vec3(1,0,1)), f.x), mix(h31(i + vec3(0,1,1)), h31(i + vec3(1,1,1)), f.x), f.y), f.z); }
float fbm3(vec3 p){ float s = 0., a = .5; for (int i = 0; i < 4; i++){ s += a * n3(p); p = p * 2.03 + vec3(1.7, 9.2, 3.3); a *= .5; } return s / .9375; }`;
        return { FH, FHD, FRAG_PT, COMMON, NOISE3 };
    };
})();
