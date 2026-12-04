/* Nyx — Nouvel onglet : thème 3D « Tesseract » — hypercube (16 sommets,
 * 32 arêtes, deux couches) tournant dans la 4e dimension, projeté en 3D. */
(function () {
    'use strict';
    window.NyxNT.scene3d({
        id: 'tess', name: 'Tesseract', seed: 9,
        hint: 'Glisse pour faire tourner dans la 4e dimension · reste appuyé pour accélérer',
        thumb(g, s, p) {
            const q = (x, y, k) => [s * (.5 + x * k), s * (.5 + y * k)];
            const sq = (k, c) => {
                g.strokeStyle = p.css(c, .8); g.lineWidth = 1.2; g.beginPath();
                const pts = [q(-1, -1, k), q(1, -1, k), q(1, 1, k), q(-1, 1, k)];
                pts.forEach((v, i) => (i ? g.lineTo(v[0], v[1]) : g.moveTo(v[0], v[1]))); g.closePath(); g.stroke();
                return pts;
            };
            const A = sq(.32, p.a), B = sq(.15, p.b);
            g.strokeStyle = p.css(p.spark, .55);
            for (let i = 0; i < 4; i++) { g.beginPath(); g.moveTo(A[i][0], A[i][1]); g.lineTo(B[i][0], B[i][1]); g.stroke(); }
            g.fillStyle = p.css(p.spark, .95);
            for (const v of A.concat(B)) { g.beginPath(); g.arc(v[0], v[1], 1.8, 0, 6.2832); g.fill(); }
        },
        create(S) {
            const { gl, K, M, G, ease, reduce, phone } = S;
            return {
                fog: new Float32Array([2.2, .22, .15]), bg: S.bgParams({ glow: new Float32Array([0, -.1, .6, .08]) }),
                yaw: .4, r4: new Float32Array(3), speed: 1,
                build() {
                    this.prog = K.program(G.COMMON + `
attribute vec4 aA; attribute vec4 aB; attribute vec2 aU; uniform vec3 uR4;
vec4 rot(vec4 p, float a, int axis){ float c = cos(a), s = sin(a);
  if (axis == 0) return vec4(c * p.x - s * p.w, p.y, p.z, s * p.x + c * p.w);
  if (axis == 1) return vec4(p.x, c * p.y - s * p.w, p.z, s * p.y + c * p.w);
  return vec4(p.x, p.y, c * p.z - s * p.w, s * p.z + c * p.w); }
void main(){
  float u = aU.x, layer = aU.y;
  vec4 p4 = mix(aA, aB, u) * (layer > .5 ? .48 : 1.);
  p4 = rot(p4, uR4.x, 0); p4 = rot(p4, uR4.y, 1); p4 = rot(p4, uR4.z, 2);
  vec3 p = p4.xyz / (2.8 - p4.w) * 1.15;
  float vert = max(1. - smoothstep(0., .04, u), smoothstep(.96, 1., u));
  vec3 col = mix(uA, uB, .5 + .5 * p4.w);
  col = mix(col, uHi, vert * .8 + (layer > .5 ? .25 : 0.));
  emit(p, .7 + vert * 3.6, col, .55 + vert * .45); }`, G.FRAG_PT);
                    // 16 sommets, 32 arêtes, 2 couches (extérieure + intérieure)
                    const V = []; for (let i = 0; i < 16; i++) V.push([i & 1 ? 1 : -1, i & 2 ? 1 : -1, i & 4 ? 1 : -1, i & 8 ? 1 : -1]);
                    const E = []; for (let i = 0; i < 16; i++) for (let b = 0; b < 4; b++) { const j = i ^ (1 << b); if (i < j) E.push([i, j]); }
                    const per = phone ? 320 : 480, n = E.length * per * 2, A = new Float32Array(n * 4), B = new Float32Array(n * 4), U = new Float32Array(n * 2);
                    let k = 0;
                    for (let layer = 0; layer < 2; layer++) for (const [i, j] of E) for (let s = 0; s < per; s++) {
                        A.set(V[i], k * 4); B.set(V[j], k * 4); U[k * 2] = s / (per - 1); U[k * 2 + 1] = layer; k++;
                    }
                    this.mesh = K.mesh([['aA', K.buffer(A), 4], ['aB', K.buffer(B), 4], ['aU', K.buffer(U), 2]], n);
                },
                drag(dx, dy) { this.r4[0] += dx * .006; this.r4[1] += dy * .006; },
                update(hold) {
                    if (!S.P.down) this.yaw += .048 * S.dt * (reduce ? 0 : 1);
                    this.speed += ((hold ? 4 : 1) - this.speed) * ease(2);
                    const k = S.dt * this.speed; this.r4[0] += k * .23; this.r4[1] += k * .17; this.r4[2] += k * .11;
                    M.perspective(S.portrait ? 1.05 : .8, S.W / S.H, .1, 50); M.viewYP(this.yaw, .25, S.portrait ? 4.6 : 3.6, .25);
                },
                draw() { const u = S.common(this.prog, this.fog); gl.uniform3fv(u.uR4, this.r4); S.blendPoints(); K.draw(this.prog, this.mesh); },
            };
        },
    });
})();
