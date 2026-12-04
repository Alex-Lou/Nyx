/* Nyx — Nouvel onglet : thème 3D « Méduses » — 7 méduses bioluminescentes
 * (ombrelle pulsante, festons, cœur à 4 lobes, bras buccaux, tentacules à
 * onde retardée), neige marine, rayons venus de la surface. Seules les 7
 * positions / vitesses passent du JS au GPU (uniformes).
 * Thème clair : mélange normal, cœurs plus grands et plus foncés (uInk). */
(function () {
    'use strict';
    const NJ = 7;
    window.NyxNT.scene3d({
        id: 'meduses', name: 'Méduses', seed: 9,
        hint: 'Approche le doigt : les méduses s\'écartent · touche l\'eau pour une onde de lumière',
        thumb(g, s, p) {
            for (const [x, y, r, c] of [[.36, .4, .17, p.a], [.7, .62, .12, p.b]]) {
                const cx = x * s, cy = y * s, R = r * s;
                const gr = g.createRadialGradient(cx, cy, 0, cx, cy, R * 1.6);
                gr.addColorStop(0, p.css(c, .35)); gr.addColorStop(1, p.css(c, 0));
                g.fillStyle = gr; g.fillRect(0, 0, s, s);
                g.strokeStyle = p.css(c, .9); g.lineWidth = 1.2;
                g.beginPath(); g.ellipse(cx, cy, R, R * .8, 0, Math.PI, 0); g.stroke();
                g.lineWidth = .9;
                for (let k = 0; k < 5; k++) {
                    const tx = cx - R * .8 + k * R * .4; g.beginPath(); g.moveTo(tx, cy);
                    for (let j = 1; j <= 8; j++) g.lineTo(tx + Math.sin(j * .9 + k) * R * .12, cy + j * R * .2);
                    g.strokeStyle = p.css(c, .55); g.stroke();
                }
            }
        },
        create(S) {
            const { gl, K, M, G, rnd, ease, clamp } = S;
            return {
                fog: new Float32Array([5.5, .1, .14]),
                bg: S.bgParams({ glow: new Float32Array([.15, 1.05, .9, .2]), glowRole: 'b', fx: new Float32Array([.13, 0, 0, 0]), grad: new Float32Array([-1, 1.1]) }),
                J: [], uJ: new Float32Array(32), uJV: new Float32Array(32), rip: new Float32Array([0, 0, 0, 99]), CAMZ: 7.5, RATE: .42, fov: 1,
                build() {
                    for (let i = 0; i < NJ; i++) {
                        const z = -3.6 + i / (NJ - 1) * 4.6 + (rnd() - .5) * .6;
                        const hh = Math.tan(.5) * (this.CAMZ - z);   // abscisses en quinconce, hauteurs étagées
                        this.J.push({ x: (((i * .618 + .2) % 1) - .5) * hh * .78, y: -hh + (i * .43 % 1) * hh * 1.9, z, vx: 0, vy: .2, vz: 0, s: .5 + rnd() * .3, ph: rnd() });
                    }
                    // aD = (méduse, genre, u, v), aR = aléa
                    const D = [], add = (j, kind, u, v) => D.push(j, kind, u, v, rnd());
                    for (let j = 0; j < NJ; j++) {
                        for (let m = 0; m < 22; m++) for (let i = 0; i < 34; i++) add(j, 0, .03 + i / 33 * .97, m / 22);   // méridiens
                        for (const uu of [.32, .55, .76, .9]) for (let i = 0; i < 96; i++) add(j, 0, uu, i / 96);         // parallèles
                        for (let i = 0; i < 260; i++) add(j, 1, 1, i / 260);                                              // bord
                        for (let i = 0; i < 240; i++) add(j, 2, Math.sqrt(rnd()), rnd());                                  // cœur
                        for (let a = 0; a < 4; a++) for (let i = 0; i < 120; i++) add(j, 3, i / 119, a);                  // bras buccaux
                        for (let k = 0; k < 14; k++) for (let i = 0; i < 64; i++) add(j, 4, i / 63, k);                   // tentacules
                    }
                    const data = new Float32Array(D), b = K.buffer(data);
                    this.mesh = K.mesh([['aD', b, 4, 20, 0], ['aR', b, 1, 20, 16]], data.length / 5);
                    this.prog = K.program(G.COMMON + `
attribute vec4 aD; attribute float aR;
uniform vec4 uJ[${NJ}], uJV[${NJ}], uRip; uniform float uRate;
float bump(float c){ return smoothstep(0., .16, c) * (1. - smoothstep(.16, .72, c)); }
vec3 bell(float u, float th, float c){
  float phi = u * 1.38;
  float r = sin(phi) * (1. - .26 * c * u * u) * .92 + .05 * pow(u, 6.) * (1. - c);
  r *= 1. + .03 * sin(th * 16.) * u * u * u;
  float y = cos(phi) * (1. + .18 * c) - .12 * c * u * u;
  return vec3(cos(th) * r, y, sin(th) * r); }
void main(){
  int j = int(aD.x + .5); vec4 J = uJ[j], JV = uJV[j];
  float kind = aD.y, u = aD.z, v = aD.w;
  float c = bump(fract(uT * uRate + JV.w));
  float tilt = clamp(-JV.x * .7, -.45, .45), ct = cos(tilt), st = sin(tilt);
  vec3 hue = mix(uA, uB, fract(aD.x * .41 + .12));
  vec3 p, col = hue; float sz = 1., a = .6, s = 0.;
  if (kind < .5) { p = bell(u, v * 6.2832, c); a = .3 + .45 * u * u; sz = 1.05; col = mix(hue, uHi, .05 + .25 * u * u); }
  else if (kind < 1.5) { p = bell(1., v * 6.2832, c) * (1. + (aR - .5) * .03); a = 1.; sz = 1.9; col = mix(hue, uHi, .45); }
  else if (kind < 2.5) {
    float th = v * 6.2832, lobe = .45 + .55 * pow(abs(cos(2. * th)), 2.), rr = u * .4 * lobe;
    p = vec3(cos(th) * rr, .5 + (aR - .5) * .18 - .06 * c, sin(th) * rr);
    float soft = step(.8, aR); sz = mix(3., 11., soft); a = mix(.2, .07, soft); col = mix(uHi, hue, mix(.4, .7, soft)); }
  else if (kind < 3.5) {
    s = u; float th = v * 1.5708 + .5;
    float wv = sin(s * 6. - uT * 1.3 + v * 1.7 - c * 2.) * .14 * s;
    float fr = (.04 + .08 * sin(s * 3.1416)) * (.6 + .4 * sin(s * 38. + aR * 6.2832)), fa = aR * 6.2832 + s * 16.;
    p = vec3(cos(th) * .1 * (1. + s) + cos(th + 1.57) * wv, .3 - s * 1.7, sin(th) * .1 * (1. + s) + sin(th + 1.57) * wv) + vec3(cos(fa), 0., sin(fa)) * fr;
    sz = 1.35; a = .6 * (1. - s * .55); col = mix(hue, uHi, .2); }
  else {
    s = u; float k = v, th = (k + .5) / 14. * 6.2832;
    float cd = bump(fract(uT * uRate + JV.w - s * .4));
    vec3 rim = bell(1., th, cd) * .95;
    float len = 2.4 + 1.1 * fract(k * .618);
    p = rim + vec3(-rim.x * s * .3 + sin(s * 8. - uT * 1.8 + k * 1.3) * .16 * s, -s * len, -rim.z * s * .3 + cos(s * 6. - uT * 1.25 + k * 2.1) * .13 * s);
    float bead = pow(fract(s * 4. - uT * .55 + k * .37), 16.);
    sz = .95 + bead * 2.2; a = (.75 + bead * .6) * (1. - s * .78); col = mix(hue, uHi, bead * .8); }
  p = vec3(ct * p.x - st * p.y, st * p.x + ct * p.y, p.z) * J.w;
  p += J.xyz - JV.xyz * pow(s, 1.3) * 1.3;
  float rd = length(p - uRip.xyz), ring = exp(-pow((rd - uRip.w * 2.6) * 2.2, 2.)) * exp(-uRip.w * .7);
  col = mix(col, uHi, clamp(ring * 1.6, 0., 1.)); a = a * (.78 + .45 * c) + ring * .7; sz += ring * 1.4;
  if (uLight > .5) { col = mix(col, uHi, .35); a = min(1., a * 2.2); }
  emit(p, sz, col, a); }`, G.FRAG_PT);
                    // Neige marine + bokeh proches.
                    this.sprog = K.program(G.COMMON + `
attribute vec4 aS; uniform vec4 uRip;
void main(){
  vec3 p = vec3((aS.x - .5) * 10., mod(aS.y * 14. - uT * (.04 + .07 * aS.w), 14.) - 7., -8. + aS.z * 13.);
  p.x += sin(uT * .2 + aS.w * 30.) * .25; p.z += cos(uT * .17 + aS.w * 20.) * .2;
  float tw = .5 + .5 * sin(uT * .9 + aS.w * 50.), big = step(.975, aS.w);
  float rd = length(p - uRip.xyz), ring = exp(-pow((rd - uRip.w * 2.6) * 2., 2.)) * exp(-uRip.w * .7);
  emit(p, mix(.45 + tw * .5, 6., big) + ring * 2., mix(mix(uB, uHi, .5), uHi, ring), mix(.2 + tw * .3, .05, big) + ring * .9); }`, G.FRAG_PT);
                    const n = 2600, d = new Float32Array(n * 4); for (let i = 0; i < n * 4; i++) d[i] = rnd();
                    this.snow = K.mesh([['aS', K.buffer(d), 4]], n);
                },
                // Point du doigt dans le plan z donné (caméra fixe regardant -z).
                finger(x, y, z) {
                    const f = Math.tan(this.fov / 2), dist = M.eye[2] - z;
                    return [M.eye[0] + (x / S.W * 2 - 1) * f * S.W / S.H * dist, M.eye[1] + (1 - y / S.H * 2) * f * dist];
                },
                tap(x, y) { const p = this.finger(x, y, -1); this.rip[0] = p[0]; this.rip[1] = p[1]; this.rip[2] = -1; this.rip[3] = 0; },
                update() {
                    const t = S.t, dt = S.dt, W = S.W, H = S.H, P = S.P;
                    this.fov = S.portrait ? 1.0 : .8;
                    M.perspective(this.fov, W / H, .1, 60);
                    M.lookAt(Math.sin(t * .07) * .35, .2 + Math.sin(t * .05) * .2, this.CAMZ, 0, .3, 0);
                    const f = Math.tan(this.fov / 2), damp = Math.exp(-dt * 1.4);
                    let fx = 0, fy = 0;
                    for (let i = 0; i < NJ; i++) {
                        const j = this.J[i];
                        const cyc = (t * this.RATE + j.ph) % 1, c = (cyc < .16 ? cyc / .16 : 1) * (cyc < .16 ? 1 : 1 - clamp((cyc - .16) / .56, 0, 1));
                        j.vy += ((.08 + .55 * c) * j.s * 1.6 - j.vy) * ease(2.5);   // poussée au rythme de la contraction
                        j.vx += Math.sin(t * .23 + i * 1.7) * .05 * dt;
                        if (P.down) {
                            const dist = this.CAMZ - j.z; fx = M.eye[0] + (P.x / W * 2 - 1) * f * W / H * dist; fy = M.eye[1] + (1 - P.y / H * 2) * f * dist;
                            const dx = j.x - fx, dy = j.y + .1 - fy, d = Math.hypot(dx, dy) + 1e-3;
                            if (d < 2.1) { const k = (2.1 - d) / 2.1 * 3.2 * dt; j.vx += dx / d * k; j.vy += dy / d * k * .7; }
                        }
                        j.vx *= damp; j.x += j.vx * dt; j.y += j.vy * dt;
                        const hh = f * (this.CAMZ - j.z), hw = hh * W / H;
                        if (j.x > hw * .95) j.vx -= dt * .6;
                        if (j.x < -hw * .95) j.vx += dt * .6;
                        if (j.y > hh + 1.2) { j.y = -hh - 2.6; j.x = (rnd() - .5) * hw * 1.4; }
                        const o = i * 4; this.uJ[o] = j.x; this.uJ[o + 1] = j.y; this.uJ[o + 2] = j.z; this.uJ[o + 3] = j.s;
                        this.uJV[o] = j.vx; this.uJV[o + 1] = j.vy; this.uJV[o + 2] = 0; this.uJV[o + 3] = j.ph;
                    }
                    this.rip[3] += dt;
                },
                draw() {
                    S.ink = 1;
                    S.blendPoints();
                    let u = S.common(this.sprog, this.fog); gl.uniform4fv(u.uRip, this.rip); K.draw(this.sprog, this.snow, 0, S.count(this.snow.n));
                    u = S.common(this.prog, this.fog); gl.uniform4fv(u.uJ, this.uJ); gl.uniform4fv(u.uJV, this.uJV); gl.uniform4fv(u.uRip, this.rip); gl.uniform1f(u.uRate, this.RATE);
                    K.draw(this.prog, this.mesh);
                },
            };
        },
    });
})();
