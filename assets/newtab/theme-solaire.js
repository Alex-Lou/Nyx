/* Nyx — Nouvel onglet : thème 3D « Système solaire » — Soleil émissif et
 * couronne, 8 planètes éclairées (Lambert + limbe), bandes des géantes,
 * anneau de Saturne (ombre de la planète), Lune, lunes galiléennes, Titan,
 * orbites à traînée, ceintures, étoiles. Toucher une planète = s'en
 * approcher ; appui long = le temps file.
 * Téléphone (portrait), vue d'ensemble : planètes agrandies pour rester
 * lisibles ; elles reprennent leur taille dès qu'on en choisit une.
 * Thème clair : points en mélange normal, cœurs plus marqués (uInk). */
(function () {
    'use strict';
    const PLANETS = [ // nom, sous-titre, orbite, rayon, rôle, rôle 2, genre (0 roche, 1 gaz, 2 terre, 3 glace), inclinaison
        ['Mercure', 'planète rocheuse', 1.45, 0.102, 'shadow', 'hi2', 0, .03],
        ['Vénus', 'atmosphère dense', 1.95, 0.168, 'hi2', 'b', 3, .05],
        ['Terre', 'et la Lune', 2.5, 0.186, 'leafA', 'bDeep', 2, .41],
        ['Mars', 'la planète rouge', 3.05, 0.132, 'a', 'shadow', 0, .44],
        ['Jupiter', 'géante gazeuse · 4 lunes', 4.25, 0.528, 'mid', 'b', 1, .05],
        ['Saturne', 'anneaux et Titan', 5.45, 0.432, 'b', 'hi2', 1, .47],
        ['Uranus', 'géante de glace', 6.45, 0.288, 'leafB', 'hi2', 3, 1.7],
        ['Neptune', 'géante de glace', 7.3, 0.276, 'bDeep', 'b', 3, .5],
    ];
    const MOONS = [ // planète, distance (× rayon), rayon, vitesse
        [2, 2.6, .045, 1.9], [4, 1.6, .045, 2.6], [4, 2.0, .04, 1.9], [4, 2.5, .06, 1.35], [4, 3.1, .055, .95], [5, 3.0, .055, 1.1]];
    // Agrandissement en vue d'ensemble sur écran portrait (roches / géantes).
    const BIG_ROCK = .75, BIG_GIANT = .3;

    window.NyxNT.scene3d({
        id: 'solaire', name: 'Système solaire', seed: 9,
        hint: 'Glisse pour tourner autour · touche une planète pour t\'en approcher · reste appuyé pour accélérer le temps',
        thumb(g, s, p) {
            g.strokeStyle = p.css(p.light ? p.shadow : p.spark, .3); g.lineWidth = 1;
            for (const d of [14, 24, 34, 42]) { g.beginPath(); g.ellipse(s * .5, s * .56, d, d * .36, 0, 0, 6.2832); g.stroke(); }
            const sun = g.createRadialGradient(s * .5, s * .56, 0, s * .5, s * .56, s * .2);
            sun.addColorStop(0, p.css(p.b, 1)); sun.addColorStop(.35, p.css(p.a, .9)); sun.addColorStop(1, p.css(p.a, 0));
            g.fillStyle = sun; g.fillRect(0, 0, s, s);
            for (const [x, y, c, r] of [[.75, .6, p.b, 4], [.27, .63, p.leaf, 3], [.86, .56, p.mid, 5], [.62, .44, p.a, 2.5]]) {
                g.fillStyle = p.css(c); g.beginPath(); g.arc(x * s, y * s, r, 0, 6.2832); g.fill();
            }
        },
        create(S) {
            const { gl, K, M, G, rnd, ease, clamp } = S;
            return {
                fog: new Float32Array([40, 0, 1]),
                bg: S.bgParams({ glow: new Float32Array([0, 0, .55, .4]), glowRole: 'a' }),
                cam: S.orbitCam(.3, .62, .02, .08, 1.35), sim: 0, warp: 1, sel: -2, focusT: 9, dist: 15, tgt: new Float64Array(3), big: 0, wv: 0,
                pos: new Float32Array(8 * 3), ang: new Float32Array(8), uAng: new Float32Array(8), orb: new Float32Array(8),
                mpos: new Float32Array(6 * 3), m4: new Float32Array(4), spin: new Float32Array(2), SUNR: .62,
                // Rayon affiché de la planète i (agrandi en vue d'ensemble portrait).
                rad(i) { return PLANETS[i][3] * (1 + this.big * (i < 4 ? BIG_ROCK : BIG_GIANT)); },
                build() {
                    for (let i = 0; i < 8; i++) { this.orb[i] = PLANETS[i][2]; this.ang[i] = i * 2.1 + rnd() * 2; }
                    // Sphère UV (normales = positions), partagée par Soleil, planètes, lunes.
                    const la = 40, lo = 64, V = new Float32Array((la + 1) * (lo + 1) * 3), I = new Uint16Array(la * lo * 6);
                    let k = 0;
                    for (let y = 0; y <= la; y++) for (let x = 0; x <= lo; x++) {
                        const th = y / la * Math.PI, ph = x / lo * Math.PI * 2, o = (y * (lo + 1) + x) * 3;
                        V[o] = Math.sin(th) * Math.cos(ph); V[o + 1] = Math.cos(th); V[o + 2] = Math.sin(th) * Math.sin(ph);
                    }
                    for (let y = 0; y < la; y++) for (let x = 0; x < lo; x++) {
                        const a = y * (lo + 1) + x, b = a + lo + 1; I[k++] = a; I[k++] = b; I[k++] = a + 1; I[k++] = a + 1; I[k++] = b; I[k++] = b + 1;
                    }
                    this.sphere = K.mesh([['aP', K.buffer(V), 3]], I.length, gl.TRIANGLES, I);
                    const SVS = `precision highp float;
attribute vec3 aP; uniform mat4 uProj, uView; uniform vec4 uM; uniform vec2 uSpin;
varying vec3 vN, vW, vO;
void main(){ vec3 n = aP; vW = uM.xyz + n * uM.w; vN = n;
  float c = cos(uSpin.x), s = sin(uSpin.x); vec3 o = vec3(c * n.x - s * n.z, n.y, s * n.x + c * n.z);
  float ct = cos(uSpin.y), st = sin(uSpin.y); vO = vec3(ct * o.x - st * o.y, st * o.x + ct * o.y, o.z);
  gl_Position = uProj * uView * vec4(vW, 1.); }`;
                    this.pprog = K.program(SVS, G.FH + G.NOISE3 + `
varying vec3 vN, vW, vO;
uniform vec3 uCol, uCol2, uEye, uAtm, uHi; uniform float uKind, uLight, uT, uSeed, uSel;
void main(){
  vec3 N = normalize(vN), L = normalize(-vW), V = normalize(uEye - vW);
  float nl = dot(N, L), lit = smoothstep(-.12, .9, nl) * smoothstep(-.12, .15, nl);
  vec3 o = normalize(vO), q = o * 1.0 + uSeed; float lat = o.y;
  vec3 base; float night = 0.;
  if (uKind < .5) {
    float n = fbm3(q * 3.2), cr = n3(q * 11.);
    base = mix(uCol * .55, uCol * 1.15, n) * (.85 + .3 * smoothstep(.55, .7, cr) - .25 * smoothstep(.7, .78, cr));
    base = mix(base, uCol2, smoothstep(.55, .85, fbm3(q * 6.)) * .3);
  } else if (uKind < 1.5) {
    float w = fbm3(q * 2.4 + vec3(uT * .01, 0., 0.));
    float b = .5 + .5 * sin(lat * 19. + w * 3.6), b2 = .5 + .5 * sin(lat * 53. + w * 6.);
    base = mix(uCol, uCol2, b * .72 + b2 * .22) * (.88 + .24 * w);
    float lon = atan(o.z, o.x), sp = length(vec2((lon - 1.2) * .55, (lat + .32) * 2.4));
    base = mix(base, mix(uCol, uHi, .15) * .78, smoothstep(.24, .1, sp) * step(.5, uSeed));
  } else if (uKind < 2.5) {
    float c = fbm3(q * 2.4), land = smoothstep(.5, .535, c);
    vec3 ocean = uCol2 * (.65 + .35 * fbm3(q * 7.)), ground = mix(uCol * .7, uCol * 1.2, fbm3(q * 9.));
    base = mix(ocean, ground, land);
    base = mix(base, vec3(.94), smoothstep(.8, .88, abs(lat)));
    float cl = smoothstep(.5, .74, fbm3(q * 3.1 + vec3(uT * .025, 0., uT * .015)));
    base = mix(base, vec3(.95), cl * .7);
    base += (1. - land) * (1. - cl) * pow(max(dot(N, normalize(L + V)), 0.), 50.) * .55 * lit;
    night = land * (1. - cl) * step(.74, n3(q * 70.)) * smoothstep(.1, -.25, nl) * (1. - uLight);
  } else {
    float w = fbm3(q * 1.8);
    base = mix(uCol, uCol2, (.5 + .5 * sin(lat * 8. + w * 2.2)) * .35 + w * .2);
  }
  float amb = uLight > .5 ? .3 : .07;
  vec3 col = base * (amb + (1. - amb) * lit);
  col += uHi * night * .9;
  float fres = pow(1. - max(dot(N, V), 0.), 3.);
  col += uAtm * fres * (.12 + .9 * smoothstep(-.35, .6, nl)) * (uKind > .5 ? .9 : .35);
  col += uAtm * uSel * fres * .9;
  gl_FragColor = vec4(col, 1.); }`);
                    this.sprog = K.program(SVS, G.FH + G.NOISE3 + `
varying vec3 vN, vW, vO;
uniform vec3 uA, uB, uEye; uniform float uT, uLight;
void main(){
  vec3 N = normalize(vN), V = normalize(uEye - vW); float mu = max(dot(N, V), 0.);
  vec3 o = normalize(vO);
  float g = fbm3(o * 4.5 + vec3(0., uT * .06, 0.)), g2 = n3(o * 22. + uT * .15);
  vec3 hot = mix(uB, vec3(1.), uLight > .5 ? .25 : .6);
  vec3 col = mix(uA, hot, clamp(pow(mu, .8) * .65 + g * .5 - .12, 0., 1.)) * (.92 + .14 * g2);
  col = mix(col, vec3(1.), pow(mu, 4.) * (uLight > .5 ? .15 : .45));
  col *= .6 + .4 * pow(mu, .35);
  gl_FragColor = vec4(col, 1.); }`);
                    // Anneau de Saturne : disque, bandes, division de Cassini, ombre de la planète.
                    {
                        const seg = 160, R0 = 1.28, R1 = 2.35, v = new Float32Array((seg + 1) * 2 * 2), I2 = new Uint16Array(seg * 6);
                        let q = 0;
                        for (let i = 0; i <= seg; i++) { const a = i / seg * Math.PI * 2; v.set([Math.cos(a) * R0, Math.sin(a) * R0, Math.cos(a) * R1, Math.sin(a) * R1], i * 4); }
                        for (let i = 0; i < seg; i++) { const a = i * 2; I2[q++] = a; I2[q++] = a + 1; I2[q++] = a + 2; I2[q++] = a + 2; I2[q++] = a + 1; I2[q++] = a + 3; }
                        this.ring = K.mesh([['aR', K.buffer(v), 2]], I2.length, gl.TRIANGLES, I2);
                    }
                    this.rprog = K.program(`precision highp float;
attribute vec2 aR; uniform mat4 uProj, uView; uniform vec4 uM; uniform float uTilt;
varying vec3 vW; varying float vR;
void main(){ float c = cos(uTilt), s = sin(uTilt); vec3 p = vec3(aR.x, 0., aR.y); p = vec3(c * p.x - s * p.y, s * p.x + c * p.y, p.z);
  vR = length(aR); vW = uM.xyz + p * uM.w; gl_Position = uProj * uView * vec4(vW, 1.); }`, G.FH + `
varying vec3 vW; varying float vR;
uniform vec4 uM; uniform vec3 uCol, uCol2; uniform float uLight;
float h1(float x){ return fract(sin(x * 91.17) * 4375.5); }
void main(){
  float r = vR, a = smoothstep(1.28, 1.36, r) * smoothstep(2.35, 2.22, r);
  float fine = .55 + .45 * h1(floor(r * 90.)), mid = .6 + .4 * sin(r * 31.);
  a *= fine * mid * (1. - .92 * (smoothstep(1.86, 1.9, r) - smoothstep(1.95, 1.99, r))) * (1. - .5 * smoothstep(1.55, 1.42, r));
  vec3 d = normalize(-vW), oc = vW - uM.xyz; float b = dot(oc, d), cc = dot(oc, oc) - uM.w * uM.w;
  float sh = (b < 0. && b * b - cc > 0.) ? .22 : 1.;
  vec3 col = mix(uCol, uCol2, .5 + .5 * sin(r * 13.)) * sh;
  gl_FragColor = vec4(col, a * (uLight > .5 ? .85 : .75)); }`);
                    // Points : orbites (traînée derrière la planète), ceintures, étoiles, couronne solaire.
                    this.ptprog = K.program(G.COMMON + `
attribute vec4 aS; attribute float aK;
uniform float uOrb[8], uAng[8], uSim, uSel, uSunR; uniform vec3 uEye;
void main(){
  vec3 p; vec3 col; float sz, a;
  if (aK < .5) {
    int i = int(aS.x + .5); float r = uOrb[i], th = aS.y * 6.2832;
    p = vec3(cos(th) * r, 0., sin(th) * r);
    float behind = fract((uAng[i] - th) / 6.2832), trail = exp(-behind * 9.);
    float on = step(abs(aS.x - uSel), .1);
    col = mix(mix(uA, uB, aS.x / 7.), uHi, trail * .6); sz = .9 + trail * 1.4; a = .1 + trail * .6 + on * .35;
  } else if (aK < 1.5) {
    float r = aS.x, th = aS.y + uSim * .55 / pow(r, 1.5);
    p = vec3(cos(th) * r, aS.z, sin(th) * r);
    col = mix(uA, uHi, aS.w * .4); sz = .8 + aS.w * 1.3; a = (r > 6. ? .22 : .5) * (.6 + .4 * aS.w);
  } else if (aK < 2.5) {
    p = aS.xyz * 70.; float tw = .55 + .45 * sin(uT * (.6 + aS.w * 2.) + aS.w * 80.);
    col = mix(uHi, uB, aS.w * .5); sz = 18. + aS.w * aS.w * 70.; a = (.25 + .6 * aS.w) * tw;
  } else {
    float life = fract(aS.w * 7.31 + uT * (.05 + .05 * fract(aS.w * 13.)));
    float r = uSunR * (1.06 + life * 1.5), sw = life * .6;
    vec3 d = aS.xyz; d = vec3(cos(sw) * d.x - sin(sw) * d.z, d.y, sin(sw) * d.x + cos(sw) * d.z);
    p = d * r; col = mix(uB, uA, life); sz = 1.2 + (1. - life) * 1.6; a = pow(1. - life, 2.) * smoothstep(.02, .3, life) * .55;
    vec3 e = normalize(uEye); float front = step(0., dot(p, e)), axial = length(p - e * dot(p, e));
    a *= 1. - front * (1. - smoothstep(uSunR * .9, uSunR * 1.15, axial));
  }
  if (aK < 1.5) sz *= clamp(-(uView * vec4(p, 1.)).z / 4., .2, 1.);
  emit(p, sz, col, a); }`, G.FRAG_PT);
                    const Sd = [], push = (k, x, y, z, w) => Sd.push(x, y, z, w, k);
                    for (let i = 0; i < 8; i++) for (let s = 0, n = Math.round(260 + PLANETS[i][2] * 90); s < n; s++) push(0, i, s / n, 0, 0);
                    for (let i = 0; i < 2600; i++) { const r = 3.38 + (rnd() + rnd()) * .2; push(1, r, rnd() * 6.283, (rnd() - .5) * .1, rnd()); }
                    for (let i = 0; i < 1400; i++) push(1, 8 + rnd() * 1.8, rnd() * 6.283, (rnd() - .5) * .5, rnd() * .6);
                    const sph = () => { let x, y, z, l; do { x = rnd() * 2 - 1; y = rnd() * 2 - 1; z = rnd() * 2 - 1; l = x * x + y * y + z * z; } while (l > 1 || l < .01); l = Math.sqrt(l); return [x / l, y / l, z / l]; };
                    for (let i = 0; i < 2200; i++) { const d = sph(); push(2, d[0], d[1], d[2], Math.pow(rnd(), 3)); }
                    for (let i = 0; i < 1800; i++) { const d = sph(); push(3, d[0], d[1], d[2], rnd()); }
                    const data = new Float32Array(Sd), b = K.buffer(data);
                    this.pts = K.mesh([['aS', b, 4, 20, 0], ['aK', b, 1, 20, 16]], data.length / 5);
                },
                enter() { this.sel = -2; this.dist = S.portrait ? 15.5 : 13.5; this.big = S.portrait ? 1 : 0; this.tgt.fill(0); S.label(null); },
                leave() { S.label(null); S.status(''); this.wv = 0; },
                drag(dx, dy) { this.cam.drag(dx, dy); },
                tap(x, y) { // planète la plus proche du doigt (projection de 8 centres + le Soleil)
                    let best = -2, bd = 1e9;
                    for (let i = -1; i < 8; i++) {
                        const R = i < 0 ? this.SUNR : this.rad(i), cx = i < 0 ? 0 : this.pos[i * 3], cz = i < 0 ? 0 : this.pos[i * 3 + 2];
                        const s = M.project(cx, 0, cz), rp = R * M.proj[5] / s[2] * S.H / 2, d = Math.hypot(s[0] - x, s[1] - y);
                        if (s[2] > 0 && d < Math.max(30, rp + 14) && d - rp < bd) { bd = d - rp; best = i; }
                    }
                    this.sel = best; this.focusT = 0; if (best === -2) S.label(null);
                },
                update(hold) {
                    const dt = S.dt, portrait = S.portrait;
                    this.cam.step();
                    this.warp += ((hold ? 16 : 1) - this.warp) * ease(hold ? 1.2 : 2);
                    this.sim += dt * this.warp;
                    const s = this.sel;
                    this.big += ((portrait && s === -2 ? 1 : 0) - this.big) * ease(2.2);
                    for (let i = 0; i < 8; i++) {
                        const r = PLANETS[i][2], a = this.ang[i] + this.sim * .55 / Math.pow(r, 1.5);
                        this.pos[i * 3] = Math.cos(a) * r; this.pos[i * 3 + 1] = 0; this.pos[i * 3 + 2] = Math.sin(a) * r; this.uAng[i] = ((a % 6.2832) + 6.2832) % 6.2832;
                    }
                    for (let m = 0; m < MOONS.length; m++) {
                        const [pi, dd, , sp] = MOONS[m], R = this.rad(pi), a = this.sim * sp * 1.3 + m * 1.9, o = m * 3, incl = pi === 5 ? .47 : .08;
                        this.mpos[o] = this.pos[pi * 3] + Math.cos(a) * dd * R; this.mpos[o + 1] = Math.sin(a) * dd * R * Math.sin(incl);
                        this.mpos[o + 2] = this.pos[pi * 3 + 2] + Math.sin(a) * dd * R * Math.cos(incl);
                    }
                    // vue choisie : la caméra glisse côté jour pendant 3 s, sauf si l'on tourne au doigt
                    this.focusT += dt;
                    if (s >= 0 && this.focusT < 3 && !S.P.down) {
                        const want = Math.atan2(-this.pos[s * 3], -this.pos[s * 3 + 2]) + .75;
                        let d = want - this.cam.yaw; d -= Math.round(d / 6.2832) * 6.2832; this.cam.yaw += d * ease(2); this.cam.pitch += (.32 - this.cam.pitch) * ease(2);
                    }
                    const R = s >= 0 ? this.rad(s) : this.SUNR, k = ease(3);
                    const tx = s >= 0 ? this.pos[s * 3] : 0, tz = s >= 0 ? this.pos[s * 3 + 2] : 0;
                    this.tgt[0] += (tx - this.tgt[0]) * k; this.tgt[2] += (tz - this.tgt[2]) * k;
                    const want = s === -2 ? (portrait ? 15.5 : 13.5) : R * (s === 5 ? 9 : 7.5) + .9; this.dist += (want - this.dist) * ease(2.2);
                    const off = s === -2 ? (portrait ? 1.5 : .5) : 0;   // décale le système sous le mot Nyx
                    M.perspective(portrait ? 1.2 : .8, S.W / S.H, .05, 220);
                    M.orbitLook(this.cam.yaw, this.cam.pitch, this.dist, this.tgt[0], this.tgt[1] + off * (this.dist / 15.5), this.tgt[2]);
                    M.updateVP();
                    const sun = M.project(0, 0, 0); this.bg.glow[0] = sun[0] / S.W * 2 - 1; this.bg.glow[1] = 1 - sun[1] / S.H * 2;
                    this.bg.glow[2] = clamp(this.SUNR * M.proj[5] / sun[2] * 4.2, .12, 2.5); this.bg.glow[3] = sun[2] > 0 ? (S.C.light ? .5 : .32) : 0;
                    if (s > -2) {
                        const px = s >= 0 ? this.pos[s * 3] : 0, pz = s >= 0 ? this.pos[s * 3 + 2] : 0, q = M.project(px, 0, pz), rp = R * M.proj[5] / q[2] * S.H / 2;
                        S.label(s >= 0 ? PLANETS[s][0] : 'Soleil', s >= 0 ? PLANETS[s][1] : 'notre étoile', q[0], q[1] - rp - 14);
                    }
                    const wv = this.warp > 1.5 ? Math.round(this.warp) : 0;
                    if (wv !== this.wv) { this.wv = wv; S.status(wv ? '× ' + wv + ' — le temps file' : ''); }
                },
                role(u, name, role) { gl.uniform3fv(u[name], S.C[role]); },
                draw() {
                    // Soleil + planètes + lunes (opaques) d'abord : les points sont masqués derrière eux.
                    gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.disable(gl.BLEND);
                    let u = S.common(this.sprog); this.m4.set([0, 0, 0, this.SUNR]); gl.uniform4fv(u.uM, this.m4);
                    this.spin[0] = S.t * .05; this.spin[1] = .1; gl.uniform2fv(u.uSpin, this.spin);
                    K.draw(this.sprog, this.sphere);
                    u = S.common(this.pprog);
                    for (let i = 0; i < 8; i++) {
                        const p = PLANETS[i];
                        this.m4[0] = this.pos[i * 3]; this.m4[1] = 0; this.m4[2] = this.pos[i * 3 + 2]; this.m4[3] = this.rad(i); gl.uniform4fv(u.uM, this.m4);
                        this.spin[0] = this.sim * (i > 3 ? 1.4 : .6) + i; this.spin[1] = p[7]; gl.uniform2fv(u.uSpin, this.spin);
                        this.role(u, 'uCol', p[4]); this.role(u, 'uCol2', p[5]); this.role(u, 'uAtm', i === 2 ? 'b' : p[4]);
                        gl.uniform1f(u.uKind, p[6]); gl.uniform1f(u.uSeed, i === 4 ? 1 : i * .37); gl.uniform1f(u.uSel, i === this.sel ? 1 : 0);
                        K.draw(this.pprog, this.sphere);
                    }
                    for (let m = 0; m < MOONS.length; m++) {
                        const o = m * 3, R = MOONS[m][2] * this.rad(MOONS[m][0]) / PLANETS[MOONS[m][0]][3];
                        this.m4[0] = this.mpos[o]; this.m4[1] = this.mpos[o + 1]; this.m4[2] = this.mpos[o + 2]; this.m4[3] = R; gl.uniform4fv(u.uM, this.m4);
                        this.spin[0] = 0; this.spin[1] = 0; gl.uniform2fv(u.uSpin, this.spin);
                        this.role(u, 'uCol', 'hi2'); this.role(u, 'uCol2', 'shadow'); this.role(u, 'uAtm', 'hi2');
                        gl.uniform1f(u.uKind, 0); gl.uniform1f(u.uSeed, 3 + m); gl.uniform1f(u.uSel, 0); K.draw(this.pprog, this.sphere);
                    }
                    // anneau (transparent, après les opaques)
                    gl.depthMask(false); gl.enable(gl.BLEND); gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
                    u = S.common(this.rprog); this.m4[0] = this.pos[15]; this.m4[1] = 0; this.m4[2] = this.pos[17]; this.m4[3] = this.rad(5); gl.uniform4fv(u.uM, this.m4);
                    gl.uniform1f(u.uTilt, .47); this.role(u, 'uCol', 'hi2'); this.role(u, 'uCol2', 'b'); K.draw(this.rprog, this.ring);
                    // points : étoiles, orbites à traînée, ceintures, couronne
                    S.ink = 1;
                    u = S.common(this.ptprog, this.fog);
                    gl.uniform1fv(u.uOrb, this.orb); gl.uniform1fv(u.uAng, this.uAng); gl.uniform1f(u.uSim, this.sim); gl.uniform1f(u.uSel, this.sel); gl.uniform1f(u.uSunR, this.SUNR);
                    S.blendPoints(); K.draw(this.ptprog, this.pts);
                    gl.disable(gl.DEPTH_TEST);
                },
            };
        },
    });
})();
