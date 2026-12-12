/* Nyx — Nouvel onglet : thème 3D « Récif lumineux » — un banc de poissons
 * bioluminescents en particules et deux raies manta en filaments, neige
 * marine, rayons venus de la surface.
 *
 * · Banc : comportement calculé en JS (séparation, alignement, cohésion,
 *   but errant, tourbillon spontané) sur 64 poissons (48 sur téléphone) ;
 *   chaque poisson est un nuage d'environ 250 particules dessiné sur le GPU
 *   (coque en méridiens, photophores, nageoires fines, sillage), queue en
 *   onde retardée. Seuls positions, caps, phases et éclats passent en
 *   uniformes, par lots de 16 poissons (3 vec4 chacun).
 * · Toucher : le banc s'écarte puis tourne en anneau autour du doigt et se
 *   reforme au relâcher ; une onde de lumière parcourt les particules.
 * · Recherche (`.search input`) : au focus, le banc remonte et tourne
 *   lentement autour de la barre, curieux ; chaque frappe envoie depuis la
 *   barre une impulsion lumineuse, les poissons qu'elle atteint
 *   s'illuminent et frémissent ; à l'envoi, le banc se dissout en
 *   particules aspirées en spirale par la barre puis se reforme (et au
 *   retour par « Précédent »). La recherche elle-même n'est jamais retenue.
 * · Thème clair : mélange normal, cœurs plus grands et plus foncés (uInk). */
(function () {
    'use strict';
    const NT = window.NyxNT;
    const B = 16;                                   // poissons par lot d'uniformes
    const NF = NT.device.phone ? 48 : 64, NB = NF / B, NM = 2;
    const TAU = Math.PI * 2;
    const PULSE_V = 3.4;                            // vitesse de l'impulsion de frappe (unités/s)
    const SUCK_IN = .95, SUCK_HOLD = .2, SUCK_OUT = 1.7;
    const BARZ = -.6;                               // profondeur du carrousel autour de la barre

    NT.scene3d({
        id: 'recif', name: 'Récif lumineux', seed: 23,
        hint: 'Touche l\'eau : le banc tourbillonne autour du doigt · écris une recherche, les poissons accourent',
        thumb(g, s, p) {
            // Raie vue de dessous au fond, banc en arc devant.
            const mx = .64 * s, my = .3 * s, R = .27 * s;
            const side = k => {
                g.quadraticCurveTo(mx + k * R * .4, my - R * .42, mx + k * R, my + R * .02);
                g.quadraticCurveTo(mx + k * R * .45, my + R * .02, mx + k * R * .1, my + R * .34);
            };
            g.beginPath(); g.moveTo(mx, my - R * .3); side(1); g.lineTo(mx - R * .1, my + R * .34);
            g.moveTo(mx, my - R * .3); side(-1);
            g.fillStyle = p.css(p.b, .16); g.fill();
            g.strokeStyle = p.css(p.b, .6); g.lineWidth = 1; g.stroke();
            g.beginPath();
            for (const k of [-1, 1]) { g.moveTo(mx + k * R * .1, my - R * .26); g.quadraticCurveTo(mx + k * R * .16, my - R * .45, mx + k * R * .06, my - R * .5); }
            g.moveTo(mx, my + R * .34); g.quadraticCurveTo(mx + R * .08, my + R * .7, mx - R * .04, my + R * 1.05); g.stroke();
            for (let k = 0; k < 18; k++) {                 // banc : tournesol dans une ellipse, caps alignés
                const a = k * 2.39996, r = Math.sqrt((k + .5) / 18);
                const x = .4 * s + Math.cos(a) * r * .25 * s, y = .64 * s + Math.sin(a) * r * .15 * s;
                const c = k % 4 === 0 ? p.b : p.a, L = 6 + (k * .61 % 1) * 2.5, h = -.3 + Math.sin(k * 1.7) * .15;
                const cx = Math.cos(h), sy = Math.sin(h);
                g.fillStyle = p.css(c, .8);
                g.beginPath(); g.ellipse(x, y, L * .5, L * .16, h, 0, TAU); g.fill();
                g.beginPath(); g.moveTo(x - cx * L * .42, y - sy * L * .42);
                g.lineTo(x - cx * L * .75 - sy * L * .2, y - sy * L * .75 + cx * L * .2);
                g.lineTo(x - cx * L * .75 + sy * L * .2, y - sy * L * .75 - cx * L * .2); g.closePath(); g.fill();
                g.fillStyle = p.css(p.spark, .9); g.fillRect(x + cx * L * .3 - .6, y + sy * L * .3 - .6, 1.2, 1.2);
            }
        },
        create(S) {
            const { gl, K, M, G, rnd, clamp } = S;
            const ez = (dt, k) => 1 - Math.exp(-dt * k);
            const f32 = n => new Float32Array(n);
            // État du banc (tableaux typés, aucune allocation par image).
            const px = f32(NF), py = f32(NF), pz = f32(NF), vx = f32(NF), vy = f32(NF), vz = f32(NF);
            const hx = f32(NF), hy = f32(NF), hz = f32(NF), ax = f32(NF), ay = f32(NF), az = f32(NF);
            const ph = f32(NF), ex = f32(NF), bend = f32(NF), tch = f32(NF), vari = f32(NF), sc = f32(NF), ring = f32(NF * 3);
            const W3 = f32(3);
            return {
                fog: new Float32Array([5.5, .1, .14]),
                bg: S.bgParams({ glow: new Float32Array([.15, 1.05, .9, .2]), glowRole: 'b', fx: new Float32Array([.15, 0, 0, 0]), grad: new Float32Array([-1, 1.1]) }),
                CAMZ: 8, fov: .8, time: 0,
                uF: f32(NF * 4), uD: f32(NF * 4), uE: f32(NF * 4), vF: [], vD: [], vE: [],
                uM: f32(NM * 4), uMD: f32(NM * 4), uME: f32(NM * 4), mph: f32(NM),
                rip: new Float32Array([0, 0, 0, 99]), uPul: new Float32Array([0, 0, 0, 99, 0, 0, 0, 99, 0, 0, 0, 99, 0, 0, 0, 99]), pulseN: 0,
                bar: new Float32Array([0, 1.5, BARZ, 0]), bx: 0, by: 0, barOk: false, rectDirty: true, rectAge: 0,
                focused: false, focusK: 0, orbitA: 0, wasDown: false,
                suck: 0, suckPhase: '', suckT: 0, keys: 0,
                input: null, form: null, on: null,
                build() {
                    for (let b = 0; b < NB; b++) {
                        this.vF.push(this.uF.subarray(b * B * 4, (b + 1) * B * 4));
                        this.vD.push(this.uD.subarray(b * B * 4, (b + 1) * B * 4));
                        this.vE.push(this.uE.subarray(b * B * 4, (b + 1) * B * 4));
                    }
                    // Banc initial : un nuage aligné, puis 6 s simulées (image fixe
                    // du mouvement réduit = un vrai banc).
                    for (let i = 0; i < NF; i++) {
                        px[i] = (rnd() - .5) * 3; py[i] = (rnd() - .5) * 1.4 - .4; pz[i] = (rnd() - .5) * 2 - 1;
                        vx[i] = .6 + rnd() * .2; vy[i] = (rnd() - .5) * .1; vz[i] = (rnd() - .5) * .2;
                        hx[i] = 1; hy[i] = 0; hz[i] = 0; ph[i] = rnd() * TAU;
                        vari[i] = rnd() < .2 ? .55 + rnd() * .45 : rnd() * .35;
                        sc[i] = .3 + rnd() * .1;
                        const a = i / NF * TAU * 7.3;
                        ring[i * 3] = .8 + rnd() * .45; ring[i * 3 + 1] = (rnd() - .5) * .8; ring[i * 3 + 2] = a;
                    }
                    this.fov = S.portrait ? 1 : .8;
                    for (let k = 0; k < 180; k++) { this.time += 1 / 30; this.step(1 / 30, null); }

                    // ── Poisson type : liste (genre, u, v), éléments clés d'abord,
                    // le reste mélangé — un préfixe (gouverneur) reste un poisson.
                    const key = [], rest = [];
                    for (const v of [-1, 1]) key.push([7, 0, v]);                                      // yeux
                    for (const v of [-1, 1]) for (let i = 0; i < 10; i++) key.push([1, .14 + i / 9 * .64, v]); // photophores
                    for (let m = 0; m < 7; m++) for (let i = 0; i < 18; i++) rest.push([0, .02 + i / 17 * .84, (m + .5) / 7]);
                    for (let r = 0; r < 7; r++) for (let i = 0; i < 6; i++) rest.push([2, (i + 1) / 6, r / 6]);
                    for (let r = 0; r < 4; r++) for (let i = 0; i < 5; i++) rest.push([3, i / 4, r / 3]);
                    for (let r = 0; r < 3; r++) for (let i = 0; i < 4; i++) rest.push([4, i / 3, r / 2]);
                    for (const sd of [-1, 1]) for (let r = 0; r < 2; r++) for (let i = 0; i < 4; i++) rest.push([5, (i + 1) / 4, sd * (1 + r)]);
                    for (let i = 0; i < 14; i++) rest.push([6, (i + .5) / 14, 0]);
                    for (let i = rest.length - 1; i > 0; i--) { const j = Math.floor(rnd() * (i + 1)), t = rest[i]; rest[i] = rest[j]; rest[j] = t; }
                    const T = key.concat(rest), D = [];
                    for (const [kd, u, v] of T) for (let f = 0; f < B; f++) D.push(f, kd, u, v, rnd());
                    const data = new Float32Array(D), b = K.buffer(data);
                    this.fish = K.mesh([['aD', b, 4, 20, 0], ['aR', b, 1, 20, 16]], data.length / 5);

                    const RINGS = `
uniform vec4 uRip, uPul[4];
float wave(vec3 p, vec4 r, float v){ float d = length(p - r.xyz); return exp(-pow((d - r.w * v) * 2.2, 2.)) * exp(-r.w * .75); }
float pulses(vec3 p){ return wave(p, uPul[0], ${PULSE_V.toFixed(2)}) + wave(p, uPul[1], ${PULSE_V.toFixed(2)}) + wave(p, uPul[2], ${PULSE_V.toFixed(2)}) + wave(p, uPul[3], ${PULSE_V.toFixed(2)}); }
vec3 orient(vec3 q, vec3 F, float roll){
  vec3 R = normalize(cross(F, vec3(0., 1., 0.)) + vec3(0., 0., 1e-4)), U = cross(R, F);
  float c = cos(roll), s = sin(roll);
  return F * q.x + (U * c + R * s) * q.y + (R * c - U * s) * q.z; }`;
                    this.prog = K.program(G.COMMON + RINGS + `
attribute vec4 aD; attribute float aR;
uniform vec4 uF[${B}], uD[${B}], uE[${B}], uBar; uniform float uSuck;
float prof(float s){ return pow(sin(3.1416 * pow(clamp(s, 0., 1.), .75)), 1.3); }
void main(){
  int i = int(aD.x + .5); vec4 F = uF[i], D = uD[i], E = uE[i];
  float kind = aD.y, u = aD.z, v = aD.w, ex = E.x;
  float H = .12 + .03 * E.z, Wd = .055, amp = .055 + .05 * E.w + .03 * ex;
  vec3 hue = mix(uA, uB, E.z), q, col = hue; float sz = 1., a = .3, s = 0.;
  if (kind < .5) {                                  // coque : méridiens
    s = u; float th = v * 6.2832, r = prof(s), top = .5 + .5 * cos(th);
    q = vec3(.5 - s, cos(th) * H * r, sin(th) * Wd * r);
    a = .16 + .2 * top; sz = .9; col = mix(hue, uHi, .08 + .22 * top); }
  else if (kind < 1.5) {                            // photophores du ventre
    s = u; float r = prof(s);
    q = vec3(.5 - s, -H * r * .78, v * Wd * r * .7);
    float tw = .65 + .35 * sin(uT * 1.7 + s * 9. + aR * 6.), run = pow(.5 + .5 * sin(uT * 9. - s * 14.), 6.) * ex;
    sz = 1.45 + run * 1.8; a = .5 * tw + run; col = mix(uHi, uB, .3 - .3 * min(1., run)); }
  else if (kind < 2.5) {                            // caudale fourchue
    float an = (v - .5) * 1.7, len = .24 * (.7 + 1.2 * abs(v - .5));
    s = .86 + u * .3;
    q = vec3(-.36 - cos(an) * len * u, sin(an) * len * u * 1.15, 0.);
    sz = .8; a = .36 * (1. - .45 * u); col = mix(hue, uHi, .25 * u); }
  else if (kind < 3.5) {                            // dorsale
    s = .28 + v * .26;
    q = vec3(.5 - s - u * .07, H * prof(s) + u * .11 * (1. - v * .6), 0.);
    sz = .7; a = .28 * (1. - .4 * u); }
  else if (kind < 4.5) {                            // anale
    s = .62 + v * .12;
    q = vec3(.5 - s - u * .05, -H * prof(s) - u * .06, 0.);
    sz = .7; a = .26; }
  else if (kind < 5.5) {                            // pectorales
    float sd = sign(v), ray = abs(v) - 1., fl = sin(uT * 3. + E.z * 9. + sd) * .25;
    s = .3;
    q = vec3(.2 - u * .09, -H * .3 - u * .04, sd * (Wd * .9 + u * (.07 + .02 * ray) * (1. + fl)));
    sz = .65; a = .26; }
  else if (kind < 6.5) {                            // sillage
    s = 1. + u * .6;
    q = vec3(-.5 - u * .9, (aR - .5) * .06 * u, (fract(aR * 7.3) - .5) * .07 * u);
    sz = .7 + u * .9; a = .15 * (1. - u) * (1. - u) * (.35 + E.w); col = mix(hue, uHi, .3); }
  else {                                            // yeux
    s = .07; q = vec3(.43, H * .25, v * Wd * .8);
    sz = 1.7 + ex; a = .9; col = uHi; }
  q.z += amp * (.12 + s * s) * sin(D.w - s * 5.5) + E.y * .1 * s * s;          // onde retardée + virage
  q += vec3(sin(uT * 47. + aR * 40.), sin(uT * 53. + aR * 70.), sin(uT * 59. + aR * 20.)) * .014 * ex;  // frémissement
  vec3 p = F.xyz + orient(q * F.w, D.xyz, E.y * .25);
  float rp = wave(p, uRip, 2.6), pu = pulses(p);
  col = mix(col, uHi, clamp(rp * 1.6 + pu * 1.3 + ex * .45, 0., 1.));
  a = a * (1. + ex * .9) + rp * .6 + pu * .55; sz += rp * 1.2 + pu;
  if (uSuck > 0.) {                                 // aspiration en spirale par la barre
    float k = clamp(uSuck * 1.8 - aR * .5 - clamp(length(F.xyz - uBar.xyz) * .06, 0., .3), 0., 1.);
    k = k * k * (3. - 2. * k);
    vec3 rel = p - uBar.xyz; float an = k * k * 6., c = cos(an), sn = sin(an);
    p = uBar.xyz + vec3(c * rel.x - sn * rel.z, rel.y * (1. - k * .5), sn * rel.x + c * rel.z) * (1. - k);
    col = mix(col, uHi, k * .8); a *= (1. + k) * (1. - smoothstep(.82, 1., k)); sz *= 1. - k * .4; }
  if (uLight > .5) { col = mix(col, uHi, .35); a = min(1., a * 2.2); } else a *= 1.2;
  emit(p, sz, col, a); }`, G.FRAG_PT);

                    // ── Raies manta : nervures, bords, céphaliques, queue, points.
                    const MD = [];
                    const madd = (m, kd, u, v) => MD.push(m, kd, u, v, rnd());
                    for (let m = 0; m < NM; m++) {
                        for (let r = 0; r < 22; r++) for (let i = 0; i < 30; i++) madd(m, 0, i / 29, -1 + (r + .5) / 11);   // nervures
                        for (const c of [.2, .42, .64, .84]) for (let i = 0; i < 120; i++) madd(m, 1, i / 119, c);       // lignes d'envergure
                        for (let i = 0; i < 320; i++) madd(m, 2, i / 319, 0);                                          // bord d'attaque
                        for (let i = 0; i < 240; i++) madd(m, 3, i / 239, 0);                                          // bord de fuite
                        for (const sd of [-1, 1]) for (let i = 0; i < 44; i++) madd(m, 4, i / 43, sd);                 // céphaliques
                        for (let i = 0; i < 110; i++) madd(m, 5, i / 109, 0);                                          // queue
                        for (let i = 0; i < 160; i++) madd(m, 6, rnd(), rnd());                                        // corps
                        for (const sd of [-1, 1]) for (let g = 0; g < 5; g++) for (let i = 0; i < 9; i++) madd(m, 7, i / 8, sd * (1 + g)); // fentes branchiales
                        for (let i = 0; i < 70; i++) madd(m, 8, rnd(), rnd());                                         // taches
                    }
                    const mn = MD.length / 5;                // ordre mélangé : un préfixe reste uniforme
                    for (let i = mn - 1; i > 0; i--) {
                        const j = Math.floor(rnd() * (i + 1));
                        for (let c = 0; c < 5; c++) { const t = MD[i * 5 + c]; MD[i * 5 + c] = MD[j * 5 + c]; MD[j * 5 + c] = t; }
                    }
                    const md = new Float32Array(MD), mb = K.buffer(md);
                    this.manta = K.mesh([['aM', mb, 4, 20, 0], ['aR', mb, 1, 20, 16]], mn);
                    this.mprog = K.program(G.COMMON + RINGS + `
attribute vec4 aM; attribute float aR;
uniform vec4 uM[${NM}], uMD[${NM}], uME[${NM}];
vec3 wing(float w, float c, float ph){
  float aw = abs(w), x = mix(.3 - .52 * pow(aw, 1.35), -.36 + .12 * pow(aw, .7), c) - .06 * pow(aw, 6.);
  float y = .06 * (1. - aw) * (1. - aw) * sin(3.1416 * c) + .17 * pow(aw, 1.6) * sin(ph - aw * 1.3 - c * .5);
  return vec3(x, y, w * (1. - .04 * pow(aw, 2.) * abs(sin(ph - aw * 1.3)))); }
void main(){
  int m = int(aM.x + .5); vec4 P = uM[m], D = uMD[m], E = uME[m];
  float kind = aM.y, u = aM.z, v = aM.w, ph = D.w;
  vec3 hue = mix(uB, uA, .3 + .3 * aM.x), q, col = hue; float sz = .9, a = .2;
  if (kind < .5) { q = wing(v, u, ph); a = .08 + .14 * pow(1. - u, 3.); sz = .8; }
  else if (kind < 1.5) { q = wing(u * 2. - 1., v, ph); a = .1; sz = .8; }
  else if (kind < 2.5) { q = wing(u * 2. - 1., 0., ph); a = .7; sz = 1.5; col = mix(hue, uHi, .45); }
  else if (kind < 3.5) { q = wing(u * 2. - 1., 1., ph); a = .45; sz = 1.15; col = mix(hue, uHi, .2); }
  else if (kind < 4.5) {
    q = vec3(.3 + u * .12, -.02 - .05 * u * u + .015 * sin(uT * 1.3 + v), v * (.1 + .03 * sin(u * 3.)));
    a = .5; sz = 1.; col = mix(hue, uHi, .3); }
  else if (kind < 5.5) {
    q = vec3(-.42 - u * .95, .025 * sin(ph * .5 - u * 6.) * u, .05 * sin(uT * .7 - u * 5.) * u);
    a = .42 * (1. - u * .7); sz = .8; }
  else if (kind < 6.5) {                            // corps : ovale du ventre
    float th = v * 6.2832, r = sqrt(u); q = vec3(-.06 + cos(th) * .28 * r, -.03 - .02 * (1. - r), sin(th) * .13 * r);
    a = .14 + .2 * r * r; sz = 1.; col = mix(hue, uHi, .25); }
  else if (kind < 7.5) {                            // fentes branchiales (5 de chaque côté)
    float sd = sign(v), g = abs(v) - 1.;
    q = vec3(.12 - g * .055, -.035, sd * (.1 + u * .05 + g * .006));
    a = .55; sz = .95; col = mix(hue, uHi, .5); }
  else {                                            // taches lumineuses du ventre
    float w = (u * 2. - 1.) * .55, c = .15 + v * .6;
    q = wing(w, c, ph) - vec3(0., .012, 0.);
    float tw = .5 + .5 * sin(uT * 1.1 + aR * 40.);
    a = .2 + .4 * tw; sz = 1.25; col = mix(uHi, hue, .35); }
  vec3 p = P.xyz + orient(q * P.w, D.xyz, E.x);
  float rp = wave(p, uRip, 2.6), pu = pulses(p);
  col = mix(col, uHi, clamp(rp * 1.6 + pu, 0., 1.));
  a = a * (1. + E.y) + rp * .5 + pu * .35; sz += rp + pu * .6;
  if (uLight > .5) { col = mix(col, uHi, .35); a = min(1., a * 2.2); } else a *= 1.6;
  emit(p, sz, col, a); }`, G.FRAG_PT);

                    // ── Neige marine + bokeh proches.
                    this.sprog = K.program(G.COMMON + RINGS + `
attribute vec4 aS;
void main(){
  vec3 p = vec3((aS.x - .5) * 11., mod(aS.y * 14. - uT * (.04 + .07 * aS.w), 14.) - 7., -8. + aS.z * 13.);
  p.x += sin(uT * .2 + aS.w * 30.) * .25; p.z += cos(uT * .17 + aS.w * 20.) * .2;
  float tw = .5 + .5 * sin(uT * .9 + aS.w * 50.), big = step(.975, aS.w);
  float ring = wave(p, uRip, 2.6) + pulses(p) * .8;
  emit(p, mix(.45 + tw * .5, 6., big) + ring * 2., mix(mix(uB, uHi, .5), uHi, min(1., ring)), mix(.2 + tw * .3, .05, big) + ring * .9); }`, G.FRAG_PT);
                    const n = NT.device.phone ? 1500 : 2400, d = new Float32Array(n * 4);
                    for (let i = 0; i < n * 4; i++) d[i] = rnd();
                    this.snow = K.mesh([['aS', K.buffer(d), 4]], n);
                },

                // Écran (px CSS) → monde, dans le plan z (caméra en translation pure,
                // décentrement optique M.lens compris).
                toWorld(sx, sy, z, out) {
                    const f = Math.tan(this.fov / 2), dist = M.eye[2] - z;
                    out[0] = M.eye[0] + (sx / S.W * 2 - 1) * f * dist * S.W / S.H;
                    out[1] = M.eye[1] + (1 - sy / S.H * 2 + M.lens) * f * dist;
                    out[2] = z;
                    return out;
                },

                // ── Recherche : écouteurs posés à l'entrée, retirés à la sortie.
                enter() {
                    const input = this.input = document.querySelector('.search input[name="q"]') || document.querySelector('.search input');
                    if (!input) return;
                    this.form = input.form;
                    const self = this;
                    this.on = {
                        focus() { self.focused = true; self.rectDirty = true; },
                        blur() { self.focused = false; },
                        // Focus posé par la page au chargement : le banc ne vient qu'au
                        // premier geste (toucher la barre, ou écrire).
                        poke() { if (document.activeElement === input) { self.focused = true; self.rectDirty = true; } },
                        input() { self.on.poke(); self.keyPulse(); },
                        submit() { self.startSuck(); },
                        resize() { self.rectDirty = true; },
                        pageshow(e) { if (e.persisted) self.endSuck(); },
                    };
                    input.addEventListener('focus', this.on.focus);
                    input.addEventListener('blur', this.on.blur);
                    input.addEventListener('input', this.on.input);
                    input.addEventListener('pointerdown', this.on.poke);
                    if (this.form) this.form.addEventListener('submit', this.on.submit);
                    addEventListener('resize', this.on.resize);
                    addEventListener('pageshow', this.on.pageshow);
                },
                leave() {
                    const o = this.on; if (!o) return;
                    if (this.input) {
                        this.input.removeEventListener('focus', o.focus);
                        this.input.removeEventListener('blur', o.blur);
                        this.input.removeEventListener('input', o.input);
                        this.input.removeEventListener('pointerdown', o.poke);
                    }
                    if (this.form) this.form.removeEventListener('submit', o.submit);
                    removeEventListener('resize', o.resize);
                    removeEventListener('pageshow', o.pageshow);
                    this.on = null; this.input = null; this.form = null;
                },
                keyPulse() {
                    const k = this.pulseN++ % 4, o = k * 4;
                    this.uPul[o] = this.bar[0]; this.uPul[o + 1] = this.bar[1]; this.uPul[o + 2] = this.bar[2]; this.uPul[o + 3] = 0;
                    this.keys++;
                },
                startSuck() { if (this.suckPhase !== 'in' && this.suckPhase !== 'hold') { this.suckPhase = 'in'; this.suckT = 0; } },
                endSuck() { if (this.suckPhase === 'in' || this.suckPhase === 'hold') { this.bloom(); this.suckPhase = 'out'; this.suckT = 0; } },
                // Le banc renaît de la barre : poissons replacés autour d'elle, élan vers l'extérieur.
                bloom() {
                    const b = this.bar;
                    for (let i = 0; i < NF; i++) {
                        let x = rnd() - .5, y = (rnd() - .5) * .5, z = rnd() - .5; const l = Math.hypot(x, y, z) || 1;
                        x /= l; y /= l; z /= l;
                        px[i] = b[0] + x * .3; py[i] = b[1] + y * .3; pz[i] = b[2] + z * .3;
                        vx[i] = x * 2; vy[i] = y * 2 - .3; vz[i] = z * 2; hx[i] = x; hy[i] = clamp(y, -.6, .6); hz[i] = z;
                        ex[i] = Math.max(ex[i], .6);
                    }
                },

                // Un pas du banc. P = pointeur (null pendant la pré-simulation).
                step(dt, P) {
                    if (dt <= 0) return;
                    const t = this.time, f = Math.tan(this.fov / 2), asp = S.W / S.H, lens = M.lens;
                    const ex0 = M.eye[0], ey0 = M.eye[1], ez0 = this.CAMZ, fk = this.focusK;
                    // But errant du banc (dans la moitié basse visible) et tourbillon périodique.
                    const gz = -1.4 + Math.sin(t * .07) * 1.1, gd = ez0 - gz;
                    const gx = ex0 + Math.sin(t * .09) * .42 * f * gd * asp;
                    const gy = ey0 + (lens - .22 + Math.sin(t * .11 + 1) * .2) * f * gd;
                    const mill = .55 + .45 * Math.sin(t * .05 - 1);
                    const b = this.bar, suckIn = this.suckPhase === 'in' || this.suckPhase === 'hold';
                    const down = P && P.down;
                    this.orbitA += dt * .32;
                    const rx = this.ringRX, rz = this.ringRZ;
                    for (let i = 0; i < NF; i++) {
                        let sx = 0, sy = 0, sz = 0, al = 0, aly = 0, alz = 0, cx = 0, cy = 0, cz = 0, n = 0;
                        const x = px[i], y = py[i], z = pz[i];
                        for (let j = 0; j < NF; j++) {
                            if (j === i) continue;
                            const dx = px[j] - x, dy = py[j] - y, dz = pz[j] - z, d2 = dx * dx + dy * dy + dz * dz;
                            if (d2 > 2) continue;
                            n++; al += vx[j]; aly += vy[j]; alz += vz[j]; cx += dx; cy += dy; cz += dz;
                            if (d2 < .26) { const k = 1 / (d2 + .02); sx -= dx * k; sy -= dy * k; sz -= dz * k; }
                        }
                        let fx = sx * .2, fy = sy * .2, fz = sz * .2;
                        const free = 1 - fk, coh = .45 * (1 - .8 * fk);
                        if (n) {
                            fx += (al / n - vx[i]) * 1.1 + cx / n * coh;
                            fy += (aly / n - vy[i]) * 1.1 + cy / n * coh;
                            fz += (alz / n - vz[i]) * 1.1 + cz / n * coh;
                        }
                        // But + tourbillon autour de l'axe vertical du but.
                        {
                            const dx = gx - x, dy = gy - y, dz = gz - z, l = Math.hypot(dx, dz) + .3;
                            fx += (dx * .32 - dz / l * mill * .9) * free; fy += dy * .45 * free; fz += (dz * .32 + dx / l * mill * .9) * free;
                        }
                        // Recherche : carrousel lent autour de la barre (anneau horizontal).
                        if (fk > .001) {
                            const a = ring[i * 3 + 2] + this.orbitA, r = ring[i * 3];
                            const tx = b[0] + Math.cos(a) * rx * r, ty = b[1] - .25 + ring[i * 3 + 1] * .6 - Math.sin(a) * .3, tz = b[2] + Math.sin(a) * rz * r;
                            fx += ((tx - x) * 1.6 - Math.sin(a) * .9) * fk;
                            fy += (ty - y) * 1.8 * fk;
                            fz += ((tz - z) * 1.6 + Math.cos(a) * .9) * fk;
                        }
                        if (suckIn) { fx += (b[0] - x) * .8; fy += (b[1] - y) * .8; fz += (b[2] - z) * .8; }
                        // Bords doux (champ visible à cette profondeur).
                        const dist = ez0 - z, hh = f * dist, hw = hh * asp;
                        const lx = x - ex0, ly = y - ey0 - lens * hh;
                        if (lx > hw * .9) fx -= (lx - hw * .9) * 2; else if (lx < -hw * .9) fx -= (lx + hw * .9) * 2;
                        if (ly > hh * .92) fy -= (ly - hh * .92) * 2; else if (ly < -hh * .9) fy -= (ly + hh * .9) * 2;
                        if (z > 2.4) fz -= (z - 2.4) * 2; else if (z < -4.5) fz -= (z + 4.5) * 2;
                        // Doigt : le banc s'écarte puis tourne en anneau autour.
                        let touch = 0;
                        if (down) {
                            this.toWorld(P.x, P.y, z, W3);
                            const dx = x - W3[0], dy = y - W3[1], d = Math.hypot(dx, dy) + 1e-3;
                            if (d < 2.6) {
                                touch = 1 - d / 2.6;
                                const ux = dx / d, uy = dy / d;
                                fx += (ux * (1.05 - d) * 3.2 - uy * 2.8) * touch;
                                fy += (uy * (1.05 - d) * 3.2 + ux * 2.8) * touch;
                                ex[i] = Math.min(1.2, ex[i] + dt * .5 * touch);
                            }
                        }
                        ax[i] = fx; ay[i] = fy; az[i] = fz; tch[i] = touch;
                    }
                    // Intégration, caps, phases de nage.
                    const kh = ez(dt, 5), kb = ez(dt, 4), kx = Math.exp(-dt * 1.4);
                    for (let i = 0; i < NF; i++) {
                        vx[i] += ax[i] * dt; vy[i] += ay[i] * dt; vz[i] += az[i] * dt;
                        vy[i] *= Math.exp(-dt * .8);
                        let s = Math.hypot(vx[i], vy[i], vz[i]) + 1e-5;
                        const vmax = 1.15 + ex[i] * .7 + tch[i] * 1.6 + (this.suckPhase === 'out' ? 1 : 0), vmin = .4;
                        const ks = s > vmax ? vmax / s : s < vmin ? vmin / s : 1;
                        vx[i] *= ks; vy[i] *= ks; vz[i] *= ks; s *= ks;
                        px[i] += vx[i] * dt; py[i] += vy[i] * dt; pz[i] += vz[i] * dt;
                        // Cap lissé, jamais vertical.
                        const ox = hx[i], oz = hz[i];
                        let nx = hx[i] + (vx[i] / s - hx[i]) * kh, ny = hy[i] + (vy[i] / s - hy[i]) * kh, nz = hz[i] + (vz[i] / s - hz[i]) * kh;
                        // Cap jamais trop vertical : |cap.y| ≤ 0,4 (24° au plus au-dessus ou au-dessous de l'horizontale).
                        let l = Math.hypot(nx, ny, nz) || 1; nx /= l; ny /= l; nz /= l;
                        if (ny > .4 || ny < -.4) {
                            let hl = Math.hypot(nx, nz);
                            if (hl < 1e-3) { nx = ox; nz = oz; hl = Math.hypot(nx, nz) || 1; }
                            const kk = .9165 / hl; nx *= kk; nz *= kk; ny = ny > 0 ? .4 : -.4;
                        }
                        // … ni de face : |cap.z| ≤ 0,78, le poisson garde toujours un peu de profil.
                        if (nz > .78 || nz < -.78) {
                            nz = nz > 0 ? .78 : -.78;
                            nx = (nx || ox) < 0 ? -Math.sqrt(.3916 - ny * ny) : Math.sqrt(.3916 - ny * ny);
                        }
                        hx[i] = nx; hy[i] = ny; hz[i] = nz;
                        // Virage (vitesse de lacet) → courbure du corps et gîte.
                        const yaw = (oz * nx - ox * nz) / dt;
                        bend[i] += (clamp(-yaw * .5, -1.5, 1.5) - bend[i]) * kb;
                        const sn = clamp((s - .4) / 1.2, 0, 1);
                        ph[i] = (ph[i] + dt * (7 + 10 * sn + 14 * ex[i])) % TAU;
                        ex[i] *= kx;
                        const o = i * 4;
                        this.uF[o] = px[i]; this.uF[o + 1] = py[i]; this.uF[o + 2] = pz[i]; this.uF[o + 3] = sc[i];
                        this.uD[o] = nx; this.uD[o + 1] = ny; this.uD[o + 2] = nz; this.uD[o + 3] = ph[i];
                        this.uE[o] = ex[i]; this.uE[o + 1] = bend[i]; this.uE[o + 2] = vari[i]; this.uE[o + 3] = sn;
                    }
                },
                ringRX: 2, ringRZ: 1.3,

                update() {
                    const dt = S.dt, P = S.P;
                    this.time += dt;
                    const t = this.time;
                    this.fov = S.portrait ? 1 : .8;
                    M.perspective(this.fov, S.W / S.H, .1, 60);
                    const ex0 = Math.sin(S.t * .06) * .3, ey0 = Math.sin(S.t * .045) * .15;
                    M.lookAt(ex0, ey0, this.CAMZ, ex0, ey0, 0);
                    const f = Math.tan(this.fov / 2), asp = S.W / S.H;

                    // Barre de recherche : rectangle relu au besoin (focus, taille, transition).
                    if (this.input && (this.rectDirty || (this.focused && ++this.rectAge > 20))) {
                        const r = this.input.form ? this.input.form.getBoundingClientRect() : this.input.getBoundingClientRect();
                        this.bx = r.left + r.width / 2; this.by = r.top + r.height / 2; this.bw = r.width;
                        this.barOk = r.width > 0; this.rectDirty = false; this.rectAge = 0;
                    }
                    if (this.barOk) {
                        this.toWorld(this.bx, this.by, BARZ, this.bar);
                        const hw = f * (this.CAMZ - BARZ) * asp;
                        this.ringRX = Math.min(hw * .82, this.bw / S.W * hw * 1.1);
                        this.ringRZ = Math.max(1.1, this.ringRX * .55);
                    } else { this.bar[0] = 0; this.bar[1] = f * (this.CAMZ - BARZ) * .5; this.bar[2] = BARZ; }
                    this.focusK += ((this.focused && this.barOk ? 1 : 0) - this.focusK) * ez(dt, 1.4);

                    // Aspiration (envoi) : entrée, suspension, renaissance.
                    if (this.suckPhase) {
                        this.suckT += dt;
                        if (this.suckPhase === 'in') { this.suck = clamp(this.suckT / SUCK_IN, 0, 1); if (this.suckT >= SUCK_IN) { this.suckPhase = 'hold'; this.suckT = 0; this.keyPulse(); } }
                        else if (this.suckPhase === 'hold') { this.suck = 1; if (this.suckT >= SUCK_HOLD) this.endSuck(); }
                        else { const k = clamp(this.suckT / SUCK_OUT, 0, 1); this.suck = 1 - k * k * (3 - 2 * k); if (k >= 1) { this.suckPhase = ''; this.suck = 0; } }
                    }

                    // Impulsions de frappe : le front qui atteint un poisson l'illumine.
                    for (let k = 0; k < 4; k++) {
                        const o = k * 4, a0 = this.uPul[o + 3];
                        if (a0 > 6) continue;
                        const a1 = a0 + dt, r0 = a0 * PULSE_V, r1 = a1 * PULSE_V;
                        this.uPul[o + 3] = a1;
                        for (let i = 0; i < NF; i++) {
                            const dx = px[i] - this.uPul[o], dy = py[i] - this.uPul[o + 1], dz = pz[i] - this.uPul[o + 2];
                            const d = Math.hypot(dx, dy, dz);
                            if (d > r0 && d <= r1) {
                                const w = Math.exp(-d / 2.2);
                                ex[i] = Math.min(1.4, ex[i] + w * 1.1);
                                // Les plus proches se tournent un instant vers la barre.
                                const k2 = w * .7 / (d + 1e-3);
                                vx[i] -= dx * k2 + (rnd() - .5) * w * .4; vy[i] -= dy * k2 + (rnd() - .5) * w * .4; vz[i] -= dz * k2;
                            }
                        }
                    }

                    // Toucher : onde de lumière à l'appui + petite dispersion.
                    if (P && P.down && !this.wasDown) {
                        this.toWorld(P.x, P.y, -1, this.rip); this.rip[3] = 0;
                        for (let i = 0; i < NF; i++) {
                            const dx = px[i] - this.rip[0], dy = py[i] - this.rip[1], d = Math.hypot(dx, dy) + .05;
                            if (d < 2.2) { const k = (2.2 - d) / 2.2 * 2.2 / d; vx[i] += dx * k; vy[i] += dy * k; }
                        }
                    }
                    this.wasDown = !!(P && P.down);
                    this.rip[3] += dt;

                    this.step(dt, P);

                    // Raies : grandes boucles lentes au fond.
                    for (let m = 0; m < NM; m++) {
                        const dir = m ? -1 : 1, w = m ? .036 : .045, th = t * w * dir + m * 2.4;
                        const cz = m ? -7.4 : -5.8, dist = this.CAMZ - cz, hw = f * dist * asp;
                        // Demi-tours hors champ : à l'écran, une raie traverse en largeur, vue de dessous.
                        const R = hw * 1.1 + 1.5, cy = (m ? .9 : -.9) + Math.sin(t * .05 + m) * .4, rz = m ? 1 : 1.3;
                        const x = Math.cos(th) * R, y = cy + Math.sin(th * 2) * .45, z = cz + Math.sin(th) * rz;
                        let dx = -Math.sin(th) * R * dir, dy = Math.cos(th * 2) * .9 * dir, dz = Math.cos(th) * rz * dir;
                        const l = Math.hypot(dx, dy, dz) || 1; dx /= l; dy /= l; dz /= l;
                        this.mph[m] = (this.mph[m] + dt * (1.05 + m * .15)) % TAU;
                        const o = m * 4;
                        this.uM[o] = x; this.uM[o + 1] = y; this.uM[o + 2] = z; this.uM[o + 3] = m ? 1.7 : 1.5;
                        this.uMD[o] = dx; this.uMD[o + 1] = dy; this.uMD[o + 2] = dz; this.uMD[o + 3] = this.mph[m];
                        this.uME[o] = (m ? -1.3 : 1.3) + Math.sin(t * .2 + m) * .12; this.uME[o + 1] = this.suck * .6;
                    }

                    // Halo du fond : glisse vers la barre quand elle a le focus.
                    const g = this.bg.glow, k = this.focusK;
                    const bnx = this.barOk ? this.bx / S.W * 2 - 1 : 0, bny = this.barOk ? 1 - this.by / S.H * 2 : .6;
                    g[0] = .15 + (bnx - .15) * k; g[1] = 1.05 + (bny - 1.05) * k; g[2] = .9 - .25 * k; g[3] = .2 + .1 * k + this.suck * .22;
                },
                draw() {
                    S.ink = 1;
                    S.blendPoints();
                    let u = S.common(this.sprog, this.fog);
                    gl.uniform4fv(u.uRip, this.rip); gl.uniform4fv(u.uPul, this.uPul);
                    K.draw(this.sprog, this.snow, 0, S.count(this.snow.n));
                    u = S.common(this.mprog, this.fog);
                    gl.uniform4fv(u.uRip, this.rip); gl.uniform4fv(u.uPul, this.uPul);
                    gl.uniform4fv(u.uM, this.uM); gl.uniform4fv(u.uMD, this.uMD); gl.uniform4fv(u.uME, this.uME);
                    K.draw(this.mprog, this.manta, 0, S.count(this.manta.n));
                    u = S.common(this.prog, this.fog);
                    gl.uniform4fv(u.uRip, this.rip); gl.uniform4fv(u.uPul, this.uPul);
                    gl.uniform4fv(u.uBar, this.bar); gl.uniform1f(u.uSuck, this.suck);
                    const n = Math.max(B * 24, S.count(this.fish.n));
                    for (let b = 0; b < NB; b++) {
                        gl.uniform4fv(u.uF, this.vF[b]); gl.uniform4fv(u.uD, this.vD[b]); gl.uniform4fv(u.uE, this.vE[b]);
                        K.draw(this.prog, this.fish, 0, n);
                    }
                },
            };
        },
    });
})();
