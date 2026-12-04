/* Nyx — Nouvel onglet : thème 3D « Topographie » — survol d'un relief
 * infini : grille déplacée dans le vertex shader (fbm exact, reproduit en
 * JS pour la caméra et le toucher), courbes de niveau anti-crénelées,
 * brouillard vers bg2, horizon lumineux.
 * Perf : la hauteur est calculée PAR SOMMET (et interpolée), jamais par
 * pixel — le fragment shader ne fait que tracer les courbes. */
(function () {
    'use strict';
    const TERRAIN_GLSL = `
float perm(float x){ return mod((x * 34. + 1.) * x, 289.); }
float hash2(vec2 i){ i = mod(i, 289.); return perm(perm(i.x) + i.y) / 289.; }
float vnoise(vec2 p){ vec2 i = floor(p), f = fract(p), u = f * f * f * (f * (f * 6. - 15.) + 10.);
  return mix(mix(hash2(i), hash2(i + vec2(1., 0.)), u.x), mix(hash2(i + vec2(0., 1.)), hash2(i + vec2(1., 1.)), u.x), u.y); }
float terrain(vec2 p){ vec2 q = p * .085; float h = 0., a = .5;
  for (int i = 0; i < 5; i++){ h += a * vnoise(q); q = vec2(1.6 * q.x - 1.2 * q.y, 1.2 * q.x + 1.6 * q.y) + vec2(3.1, 7.7); a *= .5; }
  return h * h * 9.5; }`;
    // Même relief côté JS (hauteur de vol, toucher → point du sol). Quelques appels par image.
    const Terrain = (() => {
        const perm = x => ((x * 34 + 1) * x) % 289, m289 = x => ((x % 289) + 289) % 289;
        const hash2 = (x, y) => perm(m289(perm(m289(x)) + m289(y))) / 289;
        function vnoise(x, y) {
            const ix = Math.floor(x), iy = Math.floor(y), fx = x - ix, fy = y - iy;
            const ux = fx * fx * fx * (fx * (fx * 6 - 15) + 10), uy = fy * fy * fy * (fy * (fy * 6 - 15) + 10);
            const a = hash2(ix, iy), b = hash2(ix + 1, iy), c = hash2(ix, iy + 1), d = hash2(ix + 1, iy + 1);
            return (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy;
        }
        return (px, pz) => {
            let qx = px * .085, qy = pz * .085, h = 0, a = .5;
            for (let i = 0; i < 5; i++) { h += a * vnoise(qx, qy); const nx = 1.6 * qx - 1.2 * qy + 3.1; qy = 1.2 * qx + 1.6 * qy + 7.7; qx = nx; a *= .5; }
            return h * h * 9.5;
        };
    })();

    window.NyxNT.scene3d({
        id: 'topo', name: 'Topographie', seed: 9,
        hint: 'Glisse pour te diriger · reste appuyé pour accélérer · touche le relief pour y poser une balise',
        thumb(g, s, p) {
            const hz = s * .38;
            g.strokeStyle = p.css(p.b, .9); g.lineWidth = 1; g.beginPath(); g.moveTo(0, hz); g.lineTo(s, hz); g.stroke();
            for (let k = 0; k < 9; k++) {
                const y0 = hz + 4 + k * k * 1.05, amp = 2 + k * .9;
                g.strokeStyle = p.css(k % 3 ? p.a : p.spark, .35 + k * .06); g.beginPath();
                for (let x = 0; x <= s; x += 3) { const y = y0 - amp * (Math.sin(x * .09 + k * 1.3) * .6 + Math.sin(x * .031 + k) * .8); if (x) g.lineTo(x, y); else g.moveTo(x, y); }
                g.stroke();
            }
        },
        create(S) {
            const { gl, K, M, G, clamp, ease, reduce } = S;
            return {
                bg: S.bgParams({ glow: new Float32Array([0, 0, .9, .22]), grad: new Float32Array([0, 1]), fx: new Float32Array([0, .8, 0, .9]), horRole: 'b' }),
                fog: new Float32Array([2, .02, .3]),
                pos: new Float64Array([1200.5, 0, 1700.5]), head: 0, pitch: -.3, fogCol: new Float32Array(3), speed: 1, alt: 3,
                beacon: new Float32Array([0, 0, 0, 99]), fov: 1.15, sv: 0,
                CELL: .4, HALF: 100,
                build() {
                    const N = this.HALF * 2 + 1, c = this.CELL, g = new Float32Array(N * N * 2), idx = new Uint16Array((N - 1) * (N - 1) * 6);
                    for (let j = 0; j < N; j++) for (let i = 0; i < N; i++) { g[(j * N + i) * 2] = (i - this.HALF) * c; g[(j * N + i) * 2 + 1] = (j - this.HALF) * c; }
                    let k = 0;
                    for (let j = 0; j < N - 1; j++) for (let i = 0; i < N - 1; i++) {
                        const a = j * N + i; idx[k++] = a; idx[k++] = a + N; idx[k++] = a + 1; idx[k++] = a + 1; idx[k++] = a + N; idx[k++] = a + N + 1;
                    }
                    this.grid = K.mesh([['aXZ', K.buffer(g), 2]], idx.length, gl.TRIANGLES, idx);
                    this.prog = K.program(`precision highp float;
attribute vec2 aXZ; uniform mat4 uProj, uView; uniform vec2 uOrigin;
varying float vH, vD, vShade; varying vec2 vW;
` + TERRAIN_GLSL + `
void main(){
  vec2 w = aXZ + uOrigin; float h = terrain(w);
  float e = .3, hx = terrain(w + vec2(e, 0.)), hz = terrain(w + vec2(0., e));
  vec3 n = normalize(vec3(h - hx, e, h - hz));
  vShade = dot(n, normalize(vec3(-.5, .7, -.4)));
  vec4 v = uView * vec4(w.x, h, w.y, 1.); vD = -v.z; vH = h; vW = w;
  gl_Position = uProj * v; }`, G.FHD + `
varying float vH, vD, vShade; varying vec2 vW;
uniform vec3 uA, uB, uHi, uBg, uBg2, uFogCol; uniform float uLight, uT, uFar, uPx; uniform vec4 uBeacon;
// Trait de niveau anti-crénelé : largeur en pixels ; au loin, couverture moyenne (pas de moiré).
float iso(float k, float px, out float halo){ float f = fract(k), d = min(f, 1. - f);
#ifdef DERIV
  float w = max(fwidth(k), 1e-4);
#else
  float w = max(vD * uPx * 4. * (.4 + (1. - vShade) * 2.), 1e-3);
#endif
  float dp = d / w, fade = smoothstep(.18, .5, w);
  halo = exp(-dp * .3) * (1. - fade);
  return mix(clamp(px * .5 - dp + .5, 0., 1.), min(px * w, 1.) * .75, fade);
}
void main(){
  float h = vH;   // hauteur interpolée depuis les sommets
  float hm, hM;
  float minor = iso(h * 5., 1.1, hm);
  float major = iso(h, 2.3, hM);
  float alt = clamp(h / 6., 0., 1.);
  vec3 lc = mix(uA, uB, smoothstep(.05, .7, alt));
  lc = mix(lc, uHi, smoothstep(.55, 1., alt) * .75);
  float bd = length(vW - uBeacon.xy), age = uBeacon.w;
  float ring = exp(-pow((bd - age * 5.) * .9, 2.)) * exp(-age * .45), spot = exp(-bd * bd * .35) * exp(-age * .25);
  float fog = smoothstep(uFar * .15, uFar, vD), near = smoothstep(.3, 2.5, vD);
  float ln = (minor * .5 + major) * near;
  vec3 col;
  if (uLight < .5) {
    col = uBg * .55 + lc * (.03 + .07 * max(vShade, 0.)) * (1. - fog * .7);
    col += lc * (ln * (1. + ring * 2.) + (hm * .08 + hM * .3) * near);
    col += uHi * (ring * (.3 + ln) + spot * (.4 + ln)) * .8;
  } else {
    col = mix(uBg, uBg2, .25 + .35 * (1. - vShade));
    col = mix(col, lc * .75, clamp(ln + hM * .1, 0., 1.));
    col = mix(col, uHi, clamp(ring * (.3 + ln) + spot * .5, 0., .9));
  }
  col = mix(col, uFogCol, fog);
  gl_FragColor = vec4(col, 1.); }`);
                    // Balise : colonne de lumière (points).
                    this.bprog = K.program(G.COMMON + `
attribute float aU; uniform vec4 uBeacon; uniform float uBy;
void main(){
  float age = uBeacon.w, u = aU;
  vec3 p = vec3(uBeacon.x, uBy + u * 5. * smoothstep(0., .6, age), uBeacon.y);
  float a = (1. - u) * exp(-age * .35) * smoothstep(0., .1, age);
  emit(p, 1.6 + (1. - u) * 3., mix(uHi, uB, u), a * (.6 + .4 * sin(u * 40. - uT * 8.))); }`, G.FRAG_PT);
                    const n = 90, d = new Float32Array(n); for (let i = 0; i < n; i++) d[i] = i / n;
                    this.bmesh = K.mesh([['aU', K.buffer(d), 1]], n);
                    this.origin = new Float32Array(2);
                },
                enter() { this.speed = 1; },
                leave() { S.status(''); this.sv = 0; },
                drag(dx, dy) { this.head -= dx * .004; this.pitch = clamp(this.pitch - dy * .003, -.7, .05); },
                tap(x, y) { // rayon depuis l'œil à travers le doigt → marche jusqu'au sol
                    const f = Math.tan(this.fov / 2), nx = (x / S.W * 2 - 1) * f * S.W / S.H, ny = (1 - y / S.H * 2) * f, v = M.view;
                    let dx = v[0] * nx + v[1] * ny - v[2], dy = v[4] * nx + v[5] * ny - v[6], dz = v[8] * nx + v[9] * ny - v[10];
                    const l = Math.hypot(dx, dy, dz); dx /= l; dy /= l; dz /= l;
                    for (let s = .5; s < 38; s += .12) {
                        const px = M.eye[0] + dx * s, py = M.eye[1] + dy * s, pz = M.eye[2] + dz * s, h = Terrain(px, pz);
                        if (py <= h) { this.beacon[0] = px; this.beacon[1] = pz; this.beacon[2] = h; this.beacon[3] = 0; return; }
                    }
                },
                update(hold) {
                    const dt = S.dt;
                    this.speed += ((hold ? 4.5 : 1) - this.speed) * ease(hold ? 1.5 : 1.1);
                    const v = 1.5 * this.speed * dt, sh = Math.sin(this.head), ch = Math.cos(this.head);
                    this.pos[0] -= sh * v; this.pos[2] -= ch * v;
                    let g = Terrain(this.pos[0], this.pos[2]);
                    for (let s = 2; s <= 8; s += 3) g = Math.max(g, Terrain(this.pos[0] - sh * s, this.pos[2] - ch * s) - s * .12);
                    const want = g + 2.9; this.alt += (want - this.alt) * (reduce ? 1 : ease(1.4)); if (this.alt < g + .7) this.alt = g + .7;
                    this.beacon[3] += dt;
                    this.fov = S.portrait ? 1.15 : .85;
                    M.perspective(this.fov, S.W / S.H, .08, 60);
                    const cp = Math.cos(this.pitch), ex = this.pos[0], ez = this.pos[2], ey = this.alt;
                    M.lookAt(ex, ey, ez, ex - sh * cp, ey + Math.sin(this.pitch), ez - ch * cp);
                    this.origin[0] = Math.floor(ex / this.CELL) * this.CELL; this.origin[1] = Math.floor(ez / this.CELL) * this.CELL;
                    // fond : horizon projeté à l'écran, étoiles qui tournent avec le cap
                    const hy = Math.tan(-this.pitch) / Math.tan(this.fov / 2);
                    this.bg.fx[2] = hy; this.bg.grad[0] = hy - .02; this.bg.grad[1] = hy + 1.1; this.bg.glow[1] = hy;
                    this.bg.starOff[0] = this.head * S.H * S.dpr * .55; this.bg.starOff[1] = this.pitch * S.H * S.dpr * .55;
                    const sv = this.speed > 1.3 ? Math.round(this.speed * 10) : 0;   // texte refait seulement s'il change
                    if (sv !== this.sv) { this.sv = sv; S.status(sv ? 'Vitesse × ' + (sv / 10).toFixed(1).replace('.', ',') : ''); }
                },
                draw() {
                    const C = S.C, fc = this.fogCol, gc = C[this.bg.glowRole], ga = C.light ? .6 * this.bg.glow[3] * .45 : this.bg.glow[3];
                    for (let i = 0; i < 3; i++) fc[i] = C.light ? C.bg2[i] + (gc[i] - C.bg2[i]) * ga : C.bg2[i] + gc[i] * ga;
                    let u = S.common(this.prog); gl.uniform3fv(u.uFogCol, fc); gl.uniform2fv(u.uOrigin, this.origin); gl.uniform1f(u.uFar, 36); gl.uniform4fv(u.uBeacon, this.beacon);
                    gl.uniform1f(u.uPx, Math.tan(this.fov / 2) * 2 / (S.H * S.dpr));
                    gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.disable(gl.BLEND); K.draw(this.prog, this.grid);
                    if (this.beacon[3] < 9) {
                        u = S.common(this.bprog, this.fog); gl.uniform4fv(u.uBeacon, this.beacon); gl.uniform1f(u.uBy, this.beacon[2]);
                        gl.depthMask(false); S.blendPoints(); K.draw(this.bprog, this.bmesh);
                    }
                    gl.disable(gl.DEPTH_TEST);
                },
            };
        },
    });
})();
