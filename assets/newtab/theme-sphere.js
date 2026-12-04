/* Nyx — Nouvel onglet : thème 3D « Sphère » — sphère de Fibonacci qui
 * ondule, anneau incliné, satellites ; toucher = onde depuis le point visé.
 * Les points de la sphère sont rangés en ordre « dispersé » (pas premier)
 * pour que le gouverneur puisse n'en tracer qu'un préfixe sans trou. */
(function () {
    'use strict';
    window.NyxNT.scene3d({
        id: 'sphere', name: 'Sphère', seed: 9,
        hint: 'Glisse pour faire tourner · touche la sphère pour envoyer une onde',
        thumb(g, s, p) {
            const n = 260, gold = Math.PI * (3 - Math.sqrt(5));
            for (let i = 0; i < n; i++) {
                const y = 1 - i / (n - 1) * 2, r = Math.sqrt(1 - y * y), th = gold * i, z = Math.sin(th) * r;
                if (z < -.2) continue;
                g.fillStyle = p.css(y > 0 ? p.a : p.b, .35 + .6 * (z + .2));
                g.fillRect(s * (.5 + Math.cos(th) * r * .34), s * (.5 - y * .34), 1.6, 1.6);
            }
            g.strokeStyle = p.css(p.spark, .55); g.lineWidth = 1;
            g.beginPath(); g.ellipse(s * .5, s * .52, s * .46, s * .08, -.1, 0, 6.2832); g.stroke();
        },
        create(S) {
            const { gl, K, M, G, rnd, phone } = S;
            return {
                fog: new Float32Array([2.2, .22, .15]), bg: S.bgParams({ glow: new Float32Array([0, -.1, .7, .1]) }),
                cam: S.orbitCam(.4, .25, .096, -1.2, 1.2), rippleO: new Float32Array([0, 0, 1]), rippleT: 99,
                build() {
                    this.prog = K.program(G.COMMON + `
attribute vec4 aP; uniform vec3 uO; uniform float uAge;
void main(){
  vec3 n = aP.xyz; float kind = aP.w;
  float wave = .035 * sin(dot(n, vec3(.6, .8, 0.)) * 9. - uT * 1.6) + .02 * sin(n.y * 14. + uT * 2.3);
  float ang = acos(clamp(dot(n, uO), -1., 1.));
  float ring = exp(-pow(ang - uAge * 1.9, 2.) * 26.) * exp(-uAge * .9);
  float r = 1. + wave + ring * .22;
  vec3 p = n * r;
  if (kind > .5 && kind < 1.5) { p = vec3(n.x * 1.55, n.y * 1.55 * .18 + n.x * .1, n.z * 1.55); }
  if (kind > 1.5) {
    float a = uT * (.35 + n.x * .2) + n.z * 6.283; float rr = 1.32 + n.y * .2;
    p = vec3(cos(a) * rr, sin(a * .7) * .35, sin(a) * rr); }
  vec3 col = mix(uA, uB, .5 + .5 * n.y);
  col = mix(col, uHi, clamp(ring * 3., 0., 1.));
  float lat = pow(abs(sin(n.y * 31.4)), 40.) + pow(abs(sin(atan(n.z, n.x) * 9.)), 60.);
  col = mix(col, uHi, lat * .35);
  float sz = kind > 1.5 ? 3.2 : kind > .5 ? .9 : 1.1 + ring * 3. + lat * .6;
  emit(p, sz, col, kind > .5 && kind < 1.5 ? .6 : .55 + lat * .45 + ring); }`, G.FRAG_PT);
                    const n = phone ? 7000 : 11000, ring = 2200, sats = 40, d = new Float32Array((n + ring + sats) * 4), g = Math.PI * (3 - Math.sqrt(5));
                    for (let k = 0; k < n; k++) {
                        const i = (k * 7919) % n;   // ordre dispersé (7919 premier avec n)
                        const y = 1 - (i / (n - 1)) * 2, r = Math.sqrt(1 - y * y), th = g * i;
                        d[k * 4] = Math.cos(th) * r; d[k * 4 + 1] = y; d[k * 4 + 2] = Math.sin(th) * r; d[k * 4 + 3] = 0;
                    }
                    for (let i = 0; i < ring; i++) { const a = i / ring * Math.PI * 2, j = 1 + (rnd() - .5) * .08; d.set([Math.cos(a) * j, 0, Math.sin(a) * j, 1], (n + i) * 4); }
                    for (let i = 0; i < sats; i++) d.set([rnd() * 2 - 1, rnd() * 2 - 1, rnd(), 2], (n + ring + i) * 4);
                    this.nSphere = n;
                    this.mesh = K.mesh([['aP', K.buffer(d), 4]], n + ring + sats);
                },
                drag(dx, dy) { this.cam.drag(dx, dy); },
                tap(x0, y0) { // direction du toucher → point de la sphère face caméra
                    const x = (x0 / S.W - .5) * 2, y = -(y0 / S.H - .52) * 2 * S.H / S.W, z = Math.sqrt(Math.max(0, 1 - x * x - y * y));
                    const cy = Math.cos(-this.cam.yaw), sy = Math.sin(-this.cam.yaw), o = this.rippleO;
                    o[0] = x * cy + z * sy; o[1] = y; o[2] = -x * sy + z * cy; this.rippleT = 0;
                },
                update() {
                    this.cam.step(); this.rippleT += S.dt;
                    M.perspective(S.portrait ? 1.05 : .8, S.W / S.H, .1, 50); M.viewYP(this.cam.yaw, this.cam.pitch, S.portrait ? 4.6 : 3.6, .25);
                },
                draw() {
                    const u = S.common(this.prog, this.fog); gl.uniform3fv(u.uO, this.rippleO); gl.uniform1f(u.uAge, this.rippleT); S.blendPoints();
                    K.draw(this.prog, this.mesh, 0, S.count(this.nSphere));
                    K.draw(this.prog, this.mesh, this.nSphere);
                },
            };
        },
    });
})();
