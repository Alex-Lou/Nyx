/* Nyx — Nouvel onglet : thème 3D « Géode » — grappe de prismes hexagonaux
 * à pointe (vrais triangles : facettes plates, liseré fresnel, teinte
 * prismatique selon l'angle de vue, arêtes lumineuses par coordonnées
 * barycentriques), socle rocheux, poussière en orbite. */
(function () {
    'use strict';
    window.NyxNT.scene3d({
        id: 'geode', name: 'Géode', seed: 9,
        hint: 'Glisse pour tourner la géode · touche pour une onde de lumière · reste appuyé pour la faire croître',
        thumb(g, s, p) {
            g.fillStyle = p.css(p.light ? p.shadow : p.bg2, p.light ? .35 : .9);
            g.beginPath(); g.ellipse(s * .5, s * .8, s * .34, s * .1, 0, 0, 6.2832); g.fill();
            const cr = [[.5, .78, 0, .62, .07], [.4, .8, -.5, .44, .06], [.62, .8, .45, .48, .06], [.3, .82, -.9, .3, .05], [.7, .82, .9, .3, .05]];
            for (const [x, y, a, l, w] of cr) {
                const dx = Math.sin(a), dy = -Math.cos(a), nx = -dy, ny = dx;
                const bx = x * s, by = y * s, tx = bx + dx * l * s, ty = by + dy * l * s;
                const gr = g.createLinearGradient(bx, by, tx, ty);
                gr.addColorStop(0, p.css(p.a, .5)); gr.addColorStop(1, p.css(p.b, .9));
                g.fillStyle = gr; g.strokeStyle = p.css(p.spark, .8); g.lineWidth = 1;
                g.beginPath(); g.moveTo(bx + nx * w * s, by + ny * w * s); g.lineTo(tx - dx * w * 1.4 * s + nx * w * s, ty - dy * w * 1.4 * s + ny * w * s);
                g.lineTo(tx, ty); g.lineTo(tx - dx * w * 1.4 * s - nx * w * s, ty - dy * w * 1.4 * s - ny * w * s); g.lineTo(bx - nx * w * s, by - ny * w * s);
                g.closePath(); g.fill(); g.stroke();
            }
        },
        create(S) {
            const { gl, K, M, G, rnd, ease } = S;
            return {
                fog: new Float32Array([4.5, .16, .2]), bg: S.bgParams({ glow: new Float32Array([0, -.05, .75, .16]), glowRole: 'mid' }),
                cam: S.orbitCam(.5, .32, .12, -.35, 1.1), pulse: 9, grow: 0,
                build() {
                    const F = [];   // entrelacé : position 3, normale 3, barycentre 3, (hauteur, id) 2
                    const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]], add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]], mul = (a, k) => [a[0] * k, a[1] * k, a[2] * k];
                    const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]], dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                    const norm = a => mul(a, 1 / Math.hypot(a[0], a[1], a[2]));
                    function tri(a, b, c, ea, eb, ec, ha, hb, hc, id, centre) {
                        let n = norm(cross(sub(b, a), sub(c, a)));
                        if (dot(n, sub(mul(add(add(a, b), c), 1 / 3), centre)) < 0) n = mul(n, -1);
                        F.push(...a, ...n, ...ea, ha, id, ...b, ...n, ...eb, hb, id, ...c, ...n, ...ec, hc, id);
                    }
                    function crystal(o, d, len, rad, tip, id, twist) {
                        d = norm(d); const u = norm(cross(d, Math.abs(d[1]) < .95 ? [0, 1, 0] : [1, 0, 0])), v = cross(d, u), Ht = len + tip;
                        const r0 = [], r1 = [];
                        for (let k = 0; k < 6; k++) {
                            const th = k * Math.PI / 3 + twist, jr = rad * (.86 + rnd() * .28), dir = add(mul(u, Math.cos(th)), mul(v, Math.sin(th)));
                            r0.push(add(o, mul(dir, jr * .92))); r1.push(add(add(o, mul(d, len)), mul(dir, jr)));
                        }
                        const apex = add(add(o, mul(d, Ht)), add(mul(u, rad * (rnd() - .5) * .35), mul(v, rad * (rnd() - .5) * .35)));
                        const cS = add(o, mul(d, len * .5)), cT = add(o, mul(d, len)), hS = len / Ht;
                        for (let k = 0; k < 6; k++) {
                            const k1 = (k + 1) % 6;
                            tri(r0[k], r0[k1], r1[k1], [1, 1, 0], [0, 1, 0], [0, 1, 1], 0, 0, hS, id, cS);
                            tri(r0[k], r1[k1], r1[k], [1, 0, 1], [0, 1, 1], [0, 0, 1], 0, hS, hS, id, cS);
                            tri(r1[k], r1[k1], apex, [1, 0, 0], [0, 1, 0], [0, 0, 1], hS, hS, 1, id, cT);
                        }
                    }
                    // Socle rocheux : icosaèdre subdivisé, bosselé, aplati (id = -1).
                    const root = [0, -1.12, 0];
                    {
                        const g = (1 + Math.sqrt(5)) / 2;
                        let V = [[-1, g, 0], [1, g, 0], [-1, -g, 0], [1, -g, 0], [0, -1, g], [0, 1, g], [0, -1, -g], [0, 1, -g], [g, 0, -1], [g, 0, 1], [-g, 0, -1], [-g, 0, 1]].map(norm);
                        let T = [[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
                        for (let s = 0; s < 2; s++) {
                            const cache = {}, T2 = [];
                            const mid = (i, j) => { const k = i < j ? i + '_' + j : j + '_' + i; if (cache[k] === undefined) { cache[k] = V.length; V.push(norm(add(V[i], V[j]))); } return cache[k]; };
                            for (const [a, b, c] of T) { const ab = mid(a, b), bc = mid(b, c), ca = mid(c, a); T2.push([a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]); }
                            T = T2;
                        }
                        V = V.map(p => { const k = .86 + rnd() * .22; return add(root, [p[0] * 1.3 * k, p[1] * .5 * k, p[2] * 1.3 * k]); });
                        for (const [a, b, c] of T) tri(V[a], V[b], V[c], [1, 0, 0], [0, 1, 0], [0, 0, 1], -.2, -.2, -.2, -1, root);
                    }
                    // Grands cristaux (10) qui rayonnent depuis le socle.
                    const N = 10;
                    for (let i = 0; i < N; i++) {
                        const pol = i === 0 ? .06 : .3 + (i / N) * .72 + rnd() * .12, az = i * 2.399 + rnd() * .4;
                        const d = [Math.sin(pol) * Math.cos(az), Math.cos(pol), Math.sin(pol) * Math.sin(az)];
                        const len = i === 0 ? 2.15 : (1.65 - i * .1) * (.8 + rnd() * .35), rad = .07 + len * .085, tip = rad * (1.5 + rnd() * .9);
                        const o = add(root, [d[0] * .55 + (rnd() - .5) * .2, .18, d[2] * .55 + (rnd() - .5) * .2]);
                        crystal(o, d, len, rad, tip, i, rnd() * 6);
                    }
                    // Druse : petits cristaux sur le socle.
                    for (let i = 0; i < 36; i++) {
                        const az = rnd() * 6.283, pol = .35 + rnd() * 1.05, nrm = [Math.sin(pol) * Math.cos(az), Math.cos(pol), Math.sin(pol) * Math.sin(az)];
                        const o = add(root, [nrm[0] * 1.2, nrm[1] * .44, nrm[2] * 1.2]), d = norm(add(add(nrm, [0, .5, 0]), [(rnd() - .5) * .6, 0, (rnd() - .5) * .6]));
                        const len = .1 + rnd() * .26; crystal(o, d, len, len * .32, len * .38, 10 + i, rnd() * 6);
                    }
                    const data = new Float32Array(F), b = K.buffer(data), st = 44;
                    this.crys = K.mesh([['aP', b, 3, st, 0], ['aN', b, 3, st, 12], ['aE', b, 3, st, 24], ['aH', b, 2, st, 36]], data.length / 11, gl.TRIANGLES);
                    this.prog = K.program(`precision highp float;
attribute vec3 aP, aN, aE; attribute vec2 aH;
uniform mat4 uProj, uView; uniform float uGrow;
varying vec3 vW, vN, vE; varying vec2 vH;
void main(){
  float s = aH.y < -.5 ? 1. : 1. + uGrow * (.07 + .08 * fract(aH.y * .618));
  vec3 root = vec3(0., -1.0, 0.), p = root + (aP - root) * s;
  vW = p; vN = aN; vE = aE; vH = aH;
  gl_Position = uProj * uView * vec4(p, 1.); }`, G.FHD + `
varying vec3 vW, vN, vE; varying vec2 vH;
uniform vec3 uEye, uA, uB, uHi, uBg, uBg2; uniform float uT, uLight, uPulse, uGrow;
float edge(float px){ float e = min(min(vE.x, vE.y), vE.z);
#ifdef DERIV
  return 1. - smoothstep(0., fwidth(e) * px, e);
#else
  return 1. - smoothstep(0., .011 * px, e);
#endif
}
void main(){
  vec3 N = normalize(vN), V = normalize(uEye - vW);
  if (dot(N, V) < 0.) N = -N;
  float rock = step(vH.y, -.5), h = max(vH.x, 0.);
  float ndv = max(dot(N, V), 0.), fres = pow(1. - ndv, 2.4);
  vec3 L = normalize(vec3(.45, .9, .3)), L2 = normalize(vec3(-.7, .15, -.55));
  float dif = max(dot(N, L), 0.), spec = pow(max(dot(N, normalize(L + V)), 0.), 60.), spec2 = pow(max(dot(N, normalize(L2 + V)), 0.), 18.);
  float ph = ndv * 1.25 + dot(N, vec3(.9, 1.6, .5)) * .3 + h * .45 + vH.y * .17 + uT * .035;
  vec3 w = .5 + .5 * cos(6.2832 * (ph + vec3(0., .33, .66))); w *= w;
  vec3 tint = (uA * w.x + uB * w.y + uHi * w.z * .55) / (w.x + w.y + w.z * .55 + 1e-3);
  float e = edge(1.5), eh = edge(6.);
  float band = exp(-pow((h - uPulse * .8 + .15) * 5., 2.)) * smoothstep(2.6, 1.3, uPulse) * (1. - rock);
  float strata = smoothstep(.93, 1., sin(h * 46. + vH.y * 2.1)) * (1. - rock);
  vec3 col;
  if (uLight < .5) {
    vec3 body = mix(uBg2 * 1.4, tint, .1 + .34 * h * h) * (.4 + .6 * dif) + tint * (.04 + .32 * pow(h, 3.));
    col = body + tint * fres * 1.05 + uHi * (spec * .8 + spec2 * .18 * h) + tint * strata * .12;
    col += mix(tint, uHi, .5) * (e * 1.1 + eh * .2) * (1. + uGrow * .7);
    col += uHi * band * (.45 + 1.4 * e + .4 * eh);
    col *= 1. + uGrow * .3;
    vec3 rk = uBg2 * (.7 + 1.2 * dif) + mix(uA, uB, .5) * (.05 + .07 * fres) + mix(uA, uB, .5) * e * .18;
    col = mix(col, rk, rock);
  } else {
    vec3 body = mix(uBg * .96, tint, .3 + .4 * h) * (.72 + .28 * dif);
    col = mix(body, tint * .8, fres * .5) + vec3(1., .97, .9) * spec * .5;
    col = mix(col, uHi, e * .85 + eh * .1);
    col = mix(col, uBg, band * (.6 + .4 * e));
    vec3 rk = mix(uBg2 * .82, uHi, .1) * (.8 + .25 * dif); rk = mix(rk, uHi, e * .3);
    col = mix(col, rk, rock);
  }
  gl_FragColor = vec4(col, 1.); }`);
                    // Poussière en orbite (~3000 points).
                    this.dprog = K.program(G.COMMON + `
attribute vec4 aS; uniform float uGrow, uPulse;
void main(){
  float r = 1.3 + aS.x * aS.x * 2.4;
  float an = aS.y * 6.2832 + uT * .32 / r * (1. + uGrow * 2.);
  vec3 p = vec3(cos(an) * r, (aS.z - .5) * (.25 + r * .32) + sin(an * 3. + aS.w * 20.) * .05, sin(an) * r);
  float c = cos(.32), s = sin(.32); p = vec3(p.x, c * p.y - s * p.z, s * p.y + c * p.z);
  p.y += .05;
  float tw = pow(.5 + .5 * sin(uT * (1.2 + aS.w * 3.) + aS.w * 90.), 6.);
  float big = step(.986, aS.w);
  float ring = exp(-pow(r - (1. + uPulse * 2.), 2.) * 6.) * smoothstep(2.6, 1.2, uPulse);
  vec3 col = mix(mix(uA, uB, aS.z), uHi, tw * .7 + ring * .6);
  emit(p, mix(.5 + tw * 1.4 + ring * 1.5, 4.5, big), col, mix(.3 + .7 * tw, .1, big) * (1. + uGrow * .8) + ring * .8); }`, G.FRAG_PT);
                    const n = 3000, d = new Float32Array(n * 4); for (let i = 0; i < n * 4; i++) d[i] = rnd();
                    this.dust = K.mesh([['aS', K.buffer(d), 4]], n);
                },
                enter() { this.pulse = 9; this.grow = 0; },
                drag(dx, dy) { this.cam.drag(dx, dy); },
                tap() { this.pulse = 0; },
                update(hold) {
                    this.cam.step(); this.pulse += S.dt; this.grow += ((hold ? 1 : 0) - this.grow) * ease(hold ? 1.6 : 1.2);
                    M.perspective(S.portrait ? .95 : .75, S.W / S.H, .1, 60);
                    M.orbitLook(this.cam.yaw, this.cam.pitch, S.portrait ? 6.6 : 5.6, 0, S.portrait ? .55 : .3, 0);
                },
                draw() {
                    let u = S.common(this.prog); gl.uniform1f(u.uPulse, this.pulse); gl.uniform1f(u.uGrow, this.grow);
                    gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.disable(gl.BLEND); K.draw(this.prog, this.crys);
                    u = S.common(this.dprog, this.fog); gl.uniform1f(u.uPulse, this.pulse); gl.uniform1f(u.uGrow, this.grow);
                    gl.depthMask(false); S.blendPoints(); K.draw(this.dprog, this.dust, 0, S.count(this.dust.n)); gl.disable(gl.DEPTH_TEST);
                },
            };
        },
    });
})();
