/* Nyx — Nouvel onglet : thème 3D « Flux » — rubans de particules en
 * courbes de Lissajous ; appui long = ils se rassemblent en sphère.
 * Tout le mouvement est dans le vertex shader ; le gouverneur réduit le
 * nombre de rubans tracés (les points sont rangés ruban par ruban). */
(function () {
    'use strict';
    window.NyxNT.scene3d({
        id: 'flux', name: 'Flux', seed: 9,
        hint: 'Glisse pour tourner autour · reste appuyé pour rassembler les rubans en sphère, lâche pour les libérer',
        thumb(g, s, p) {
            g.lineWidth = 1.1;
            for (let r = 0; r < 9; r++) {
                const a = 1 + r % 4, b = 2 + r % 3, ph = r * 2.399;
                g.strokeStyle = p.css(r % 2 ? p.a : p.b, .55); g.beginPath();
                for (let i = 0; i <= 90; i++) { const u = i / 90 * 6.2832;
                    const x = s * (.5 + .36 * Math.sin(a * u + ph)), y = s * (.5 + .28 * Math.sin(b * u + ph * 1.7));
                    if (i) g.lineTo(x, y); else g.moveTo(x, y); }
                g.stroke();
            }
        },
        create(S) {
            const { gl, K, M, G, rnd, ease, phone } = S;
            return {
                fog: new Float32Array([2.2, .22, .15]), bg: S.bgParams({ glow: new Float32Array([0, -.1, .9, .1]) }),
                cam: S.orbitCam(.4, .25, .096, -1.2, 1.2), morph: 0,
                build() {
                    // Rubans × particules le long de chaque ruban.
                    this.prog = K.program(G.COMMON + `
attribute vec4 aSeed; uniform float uMorph;   // x = ruban, y = position le long, z/w = jitter
void main(){
  float id = aSeed.x, u = aSeed.y;
  float a = 1. + mod(id * 3., 4.), b = 2. + mod(id * 5., 3.), c = 1. + mod(id * 7., 3.);
  float ph = id * 2.399, flow = u * 6.2832 + uT * (.18 + .04 * mod(id, 5.));
  vec3 p = vec3(sin(a * flow + ph), sin(b * flow + ph * 1.7 + uT * .21), cos(c * flow + ph * .6));
  p *= vec3(1.05, .78, .95);
  p += (aSeed.zwz - .5) * .035;
  vec3 sph = normalize(p + 1e-4) * 1.02;
  p = mix(p, sph, uMorph);
  float head = pow(fract(u * 3. - uT * .35 + id * .37), 14.);
  vec3 col = mix(uA, uB, .5 + .5 * sin(id * 1.3));
  col = mix(col, uHi, head * .85);
  emit(p, .85 + head * 2.4, col, .35 + head * .65 + .2 * uMorph); }`, G.FRAG_PT);
                    const ribbons = phone ? 34 : 54, per = phone ? 760 : 820, n = ribbons * per, d = new Float32Array(n * 4);
                    for (let r = 0; r < ribbons; r++) for (let i = 0; i < per; i++) {
                        const k = (r * per + i) * 4; d[k] = r; d[k + 1] = i / per; d[k + 2] = rnd(); d[k + 3] = rnd();
                    }
                    this.per = per;
                    this.mesh = K.mesh([['aSeed', K.buffer(d), 4]], n);
                },
                drag(dx, dy) { this.cam.drag(dx, dy); },
                update(hold) {
                    this.cam.step(); this.morph += ((hold ? 1 : 0) - this.morph) * ease(hold ? 2.2 : 1.6);
                    M.perspective(S.portrait ? 1.05 : .8, S.W / S.H, .1, 50); M.viewYP(this.cam.yaw, this.cam.pitch, S.portrait ? 4.6 : 3.6, .25);
                },
                draw() {
                    const u = S.common(this.prog, this.fog); gl.uniform1f(u.uMorph, this.morph); S.blendPoints();
                    // rubans entiers seulement (gouverneur)
                    K.draw(this.prog, this.mesh, 0, Math.ceil(S.count(this.mesh.n) / this.per) * this.per);
                },
            };
        },
    });
})();
