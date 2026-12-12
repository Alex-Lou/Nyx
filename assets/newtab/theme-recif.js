/* Nyx — Nouvel onglet : thème 3D « Récif lumineux » — un banc de poissons
 * bioluminescents en particules et des raies manta en filaments lumineux,
 * neige marine, rayons venus de la surface.
 *
 * · Espèces : chacune a son poisson type (liste de particules), son
 *   programme GLSL (silhouette + nage) et ses uniformes, par lots de 8
 *   individus (4 vec4 chacun : position + taille, cap + phase de nage,
 *   éclat + courbure + teinte + vitesse, réactions propres).
 * · Banc : comportement calculé en JS (séparation, alignement, cohésion,
 *   but errant, tourbillon spontané) ; maillage rangé « rang d'abord » : le
 *   préfixe tracé par le gouverneur garde chaque poisson entier.
 * · Espèces : sardines (banc), raie manta, poisson-ange, poisson-clown,
 *   poisson-lune, hippocampe, poisson-lanterne, requin, tortue, régalec ;
 *   populations prêtes (Banc, Récif varié, Abysses, Grand large) ou espèces
 *   cochées une à une (NyxNT.recif.set, enregistré sous `nyx.recif.pop`).
 * · Budget de particules fixe : le banc prend ce que les autres espèces
 *   laissent.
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
    const phone = NT.device.phone;
    const B = 8;                                    // individus par lot d'uniformes
    const TAU = Math.PI * 2;
    const PULSE_V = 3.4;                            // vitesse de l'impulsion de frappe (unités/s)
    const SUCK_IN = .95, SUCK_HOLD = .2, SUCK_OUT = 1.7;
    const BARZ = -.6;                               // profondeur du carrousel autour de la barre
    const BUDGET = phone ? 18000 : 23000, SNOW = phone ? 1500 : 2400, SCHOOL_MAX = phone ? 48 : 64;
    const clamp = (v, a, b) => v < a ? a : v > b ? b : v;

    // ── GLSL commun : ondes de lumière, repère d'un individu, en-tête, fin.
    const RINGS = `
uniform vec4 uRip, uPul[4];
float wave(vec3 p, vec4 r, float v){ float d = length(p - r.xyz); return exp(-pow((d - r.w * v) * 2.2, 2.)) * exp(-r.w * .75); }
float pulses(vec3 p){ return wave(p, uPul[0], ${PULSE_V.toFixed(2)}) + wave(p, uPul[1], ${PULSE_V.toFixed(2)}) + wave(p, uPul[2], ${PULSE_V.toFixed(2)}) + wave(p, uPul[3], ${PULSE_V.toFixed(2)}); }
vec3 orient(vec3 q, vec3 F, float roll){
  vec3 R = normalize(cross(F, vec3(0., 1., 0.)) + vec3(0., 0., 1e-4)), U = cross(R, F);
  float c = cos(roll), s = sin(roll);
  return F * q.x + (U * c + R * s) * q.y + (R * c - U * s) * q.z; }
attribute vec4 aD; attribute float aR;
uniform vec4 uF[${B}], uD[${B}], uE[${B}], uX[${B}], uBar; uniform float uSuck;
float prof(float s){ return pow(sin(3.1416 * pow(clamp(s, 0., 1.), .75)), 1.3); }`;
    // Corps d'une espèce : q (repère local : x avant, y dos, z droite ;
    // longueur 1), sz, a, col, roll ; ph = phase de nage, ex = éclat.
    const OPEN = `
void main(){
  int i = int(aD.x + .5); vec4 F = uF[i], D = uD[i], E = uE[i], X = uX[i];
  if (F.w <= 0.) { gl_Position = vec4(2., 2., 2., 1.); gl_PointSize = 1.; vCol = vec3(0.); vA = 0.; return; }
  float kind = aD.y, u = aD.z, v = aD.w, ex = E.x, ph = D.w, s = 0.;
  vec3 hue = mix(uA, uB, E.z), q = vec3(0.), col = hue; float sz = 1., a = .3, roll = E.y * .25, qv = .014;
`;
    const CLOSE = (boost, thick) => `
  q += vec3(sin(uT * 47. + aR * 40.), sin(uT * 53. + aR * 70.), sin(uT * 59. + aR * 20.)) * qv * ex;   // frémissement
  vec3 p = F.xyz + orient(q * F.w, D.xyz, roll);
  float rp = wave(p, uRip, 2.6), pu = pulses(p);
  col = mix(col, uHi, clamp(rp * 1.6 + pu * 1.3 + ex * .45, 0., 1.));
  a = a * (1. + ex * .9) + rp * .6 + pu * .55; sz += rp * 1.2 + pu;
  if (uSuck > 0.) {                                 // aspiration en spirale par la barre
    float k = clamp(uSuck * 1.8 - aR * .5 - clamp(length(F.xyz - uBar.xyz) * .06, 0., .3), 0., 1.);
    k = k * k * (3. - 2. * k);
    vec3 rel = p - uBar.xyz; float an = k * k * 6., c = cos(an), sn = sin(an);
    p = uBar.xyz + vec3(c * rel.x - sn * rel.z, rel.y * (1. - k * .5), sn * rel.x + c * rel.z) * (1. - k);
    col = mix(col, uHi, k * .8); a *= (1. + k) * (1. - smoothstep(.82, 1., k)); sz *= 1. - k * .4; }
  if (uLight > .5) { col = mix(col, uHi, .35); a = min(1., a * 2.2); } else a *= ${boost};
  emit(p, sz * ${thick.toFixed(2)}, col, a); }`;

    // ── Espèces ──────────────────────────────────────────────────────────
    // tpl(rnd) → [[genre, u, v], …] (pour le banc : éléments clés d'abord).
    const SP = {};

    // Petits poissons de banc (sardine / néon) : coque en méridiens,
    // photophores, caudale fourchue, nageoires fines, sillage.
    SP.sardine = {
        label: 'Sardines', school: true, boost: 1.2,
        tpl(rnd) {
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
            return key.concat(rest);
        },
        pre: '',
        body: `
  float H = .12 + .03 * E.z, Wd = .055, amp = .055 + .05 * E.w + .03 * ex;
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
  q.z += amp * (.12 + s * s) * sin(ph - s * 5.5) + E.y * .1 * s * s;          // onde retardée + virage
`,
    };

    // Raie manta, vue de dessous : ailes pectorales en losange arrondi
    // (bord d'attaque épais en tube de 3 filaments, bord de fuite fin,
    // membrane diffuse, nervures), battement en onde du corps vers la pointe,
    // corps bombé, lobes céphaliques enroulés, fentes branchiales, queue fine.
    SP.manta = {
        label: 'Raie manta', max: 3, def: 2, boost: 1.6, suck: false, path: true,
        tpl(rnd) {
            const T = [];
            for (const o of [0, 1, 2]) for (let i = 0; i < 240; i++) T.push([0, i / 239, o]);
            for (let i = 0; i < 260; i++) T.push([1, i / 259, 0]);
            for (let i = 0; i < 800; i++) T.push([2, rnd(), (rnd() < .5 ? -1 : 1) * (.06 + .94 * Math.pow(rnd(), .85))]);
            for (const sd of [-1, 1]) for (let k = 0; k < 11; k++) for (let i = 0; i < 18; i++) T.push([3, .04 + i / 17 * .92, sd * (.2 + .78 * (k + .5) / 11)]);
            for (const w of [-.25, -.13, 0, .13, .25]) for (let i = 0; i < 36; i++) T.push([4, .05 + i / 35 * .88, w]);
            for (const sd of [-1, 1]) for (let g = 0; g < 5; g++) for (let i = 0; i < 10; i++) T.push([5, i / 9, sd * (1 + g)]);
            for (const sd of [-1, 1]) for (const h of [0, 1]) for (let i = 0; i < 30; i++) T.push([6, i / 29, sd * (1 + h)]);
            for (let i = 0; i < 24; i++) T.push([7, i / 23, 0]);
            T.push([7, 0, 2], [7, 0, 3]);
            for (let i = 0; i < 70; i++) T.push([8, i / 69, 0]);
            for (const v of [1, 2]) for (let i = 0; i < 15; i++) T.push([8, i / 14, v]);
            for (let i = 0; i < 60; i++) T.push([9, .15 + rnd() * .45, (rnd() * 2 - 1) * .3]);
            return T;
        },
        pre: `
// Losange arrondi : bord d'attaque presque droit près du corps puis rabattu vers des pointes
// recourbées, bord de fuite concave jusqu'aux pelviennes.
float mle(float a){ return .42 - .55 * pow(a, 1.7) - .04 * pow(a, 10.); }
float mte(float a){ return -.52 + .4 * a + .14 * pow(sin(3.1416 * a), .8) - .05 * pow(a, 10.); }
// w : envergure signée [-1, 1] ; c : corde, 0 = attaque, 1 = fuite ; sd : dessus (+1) / dessous (-1).
vec3 mwing(float w, float c, float ph, float sd){
  float a = min(abs(w), 1.), k = max(a - .12, 0.) / .88;
  float x = mix(mle(a), mte(a), c), body = pow(max(1. - a / .27, 0.), 2.);
  float y = sd * (.045 * pow(c, .35) * (1. - c) * (1. - .6 * k) + .08 * body * sin(3.1416 * min(c * 1.15, 1.)));
  float wv = ph - a * 2.3 - c * .8;                // onde : du corps vers la pointe, fuite en retard
  y += .3 * pow(k, 1.45) * sin(wv);
  x -= .035 * k * k * (1. + sin(wv + 1.3));
  return vec3(x, y, w * (1. - .045 * k * k * (1. - cos(wv)))); }`,
        body: `
  roll = X.y; qv = .006; hue = mix(uB, uA, .3 + .3 * E.z); col = hue;
  if (kind < .5) {                                  // bord d'attaque : tube de 3 filaments
    float o = v - 1.;
    q = mwing(u * 2. - 1., .04 * abs(o), ph, o) - vec3(.01 * abs(o), 0., 0.);
    a = .6 - .15 * abs(o); sz = 1.3; col = mix(hue, uHi, .5); }
  else if (kind < 1.5) {                            // bord de fuite : un filament fin
    q = mwing(u * 2. - 1., 1., ph, 0.); a = .42; sz = .9; col = mix(hue, uHi, .25); }
  else if (kind < 2.5) {                            // membrane diffuse, dessus et dessous
    q = mwing(v, u, ph, aR > .5 ? 1. : -1.);
    a = (.1 + .1 * fract(aR * 7.1)) * (1. - .5 * abs(v)); sz = 1.2 + 1.8 * fract(aR * 3.7); col = mix(hue, uHi, .12); }
  else if (kind < 3.5) {                            // nervures radiales
    q = mwing(v, u, ph, 1.); a = .13 + .14 * (1. - u); sz = .8; }
  else if (kind < 4.5) {                            // dôme du corps
    q = mwing(v, u, ph, 1.); a = abs(v) > .2 ? .32 : .2; sz = .9; col = mix(hue, uHi, .25); }
  else if (kind < 5.5) {                            // fentes branchiales, sous le corps
    float sd = sign(v), g = abs(v) - 1.;
    q = vec3(.17 - g * .05, -.05, sd * (.11 + u * .06 + g * .008)); a = .3; sz = .9; col = mix(hue, uHi, .45); }
  else if (kind < 6.5) {                            // lobes céphaliques enroulés : deux spires chacun
    float sd = sign(v), h = abs(v) - 1., t = u, curl = smoothstep(.55, 1., t);
    vec3 c0 = vec3(.39 + .19 * t - .07 * curl, -.012 - .06 * t * t - .04 * curl, sd * (.165 - .03 * t));
    float th = t * 18. + h * 3.1416 + uT * .4, rr = .03 * (1. - .4 * t);
    q = c0 + vec3(0., cos(th) * rr, sin(th) * rr); a = .5; sz = .95; col = mix(hue, uHi, .45); }
  else if (kind < 7.5) {                            // bouche, yeux
    if (v > 1.5) { q = vec3(.36, .01, (v > 2.5 ? 1. : -1.) * .2); a = .9; sz = 1.6; col = uHi; }
    else { q = vec3(.415, -.02, (u * 2. - 1.) * .13); a = .35; sz = .85; } }
  else if (kind < 8.5) {                            // queue fine, pelviennes
    if (v < .5) { q = vec3(-.52 - u * .9, .02 * sin(ph * .5 - u * 5.) * u, .05 * sin(uT * .7 - u * 4.) * u); a = .38 * (1. - .7 * u); sz = .75; }
    else { float sd = v > 1.5 ? 1. : -1.; q = vec3(-.49 - u * .08, -.01, sd * (.04 + u * .07)); a = .3; sz = .8; } }
  else {                                            // taches d'épaules (dessus)
    q = mwing(v, u, ph, 1.) + vec3(0., .006, 0.);
    float tw = .5 + .5 * sin(uT * 1.1 + aR * 40.); a = .18 + .32 * tw; sz = 1.2; col = mix(uHi, hue, .3); }
`,
    };

    // ── Espèces du récif : chacune « individu » (cible errante, poste près de
    // la barre au focus, fuite au doigt), sa silhouette et sa nage.
    // X.x = éclat propre à l'espèce (leurre, rayures, nageoires…), X.y = regard.

    // Poisson-ange / chirurgien : corps haut et discoïde, rayures, dorsale et
    // anale en voiles qui filent vers l'arrière, nageoires qui s'ouvrent à la frappe.
    SP.ange = {
        label: 'Poisson-ange', max: 4, def: 3, scale: [.55, .7], speed: .32, depth: [-3, .5], freq: 4.5, ymax: .25,
        ring: 1.35, below: .7,
        tpl() {
            const T = [];
            for (const v of [-1, 1]) for (let i = 0; i < 60; i++) T.push([0, i / 59, v]);
            for (let k = 0; k < 6; k++) for (let i = 0; i < 22; i++) T.push([1, i / 21, k]);
            for (let i = 0; i < 120; i++) T.push([2, (i + .5) / 120, ((i * .618) % 1) * 2 - 1]);
            for (const kd of [3, 4]) for (let k = 0; k < 8; k++) for (let i = 0; i < 10; i++) T.push([kd, (i + 1) / 10, k / 7]);
            for (let r = 0; r < 7; r++) for (let i = 0; i < 6; i++) T.push([5, (i + 1) / 6, r / 6]);
            for (const sd of [-1, 1]) for (let r = 0; r < 3; r++) for (let i = 0; i < 4; i++) T.push([6, (i + 1) / 4, sd * (1 + r)]);
            T.push([7, 0, -1], [7, 0, 1]);
            for (let i = 0; i < 4; i++) T.push([7, i / 3, 0]);
            return T;
        },
        pre: `float angH(float s){ return .42 * pow(sin(3.1416 * pow(clamp(s, 0., 1.), .8)), .75); }`,
        body: `
  float fl = X.x, flare = 1. + .45 * fl + .2 * ex, amp = .03 + .02 * E.w;
  if (kind < .5) { s = u; q = vec3(.5 - s, v * angH(s), 0.); a = .42; sz = 1.05; col = mix(hue, uHi, .35); }     // contour
  else if (kind < 1.5) {                            // rayures verticales
    s = .2 + v * .11; float h = angH(s) * .94;
    q = vec3(.5 - s + (u - .5) * .04, (u * 2. - 1.) * h, (aR - .5) * .04);
    a = .26 + .35 * fl; sz = .95; col = mix(mod(v, 2.) < .5 ? hue : uB, uHi, .2 + .5 * fl); }
  else if (kind < 2.5) {                            // membrane du corps, deux faces
    s = u; q = vec3(.5 - s, v * angH(s), (aR > .5 ? 1. : -1.) * .05 * (1. - abs(v)) * sin(3.1416 * s)); a = .07; sz = 1.3; }
  else if (kind < 4.5) {                            // dorsale (3) et anale (4) en voiles
    float up = kind < 3.5 ? 1. : -1., sb = .25 + v * .45 * (up > 0. ? 1. : .8);
    vec2 b0 = vec2(.5 - sb, up * angH(sb)), tip = vec2(-.58, up * .52 * flare);
    vec2 pt = mix(b0, tip, u * (.4 + .6 * v));
    s = sb + u * .4; q = vec3(pt.x, pt.y + sin(uT * 2. + u * 3. + v) * .02 * u, 0.);
    a = .3 * (1. - .3 * u) * (1. + fl); sz = .8; col = mix(hue, uHi, .2 + .3 * u); }
  else if (kind < 5.5) {                            // caudale en éventail
    float an = (v - .5) * 1.; s = 1. + u * .2;
    q = vec3(-.5 - cos(an) * .17 * u, sin(an) * .17 * u, 0.); a = .3; sz = .8; }
  else if (kind < 6.5) {                            // pectorales
    float sd = sign(v), r = abs(v) - 1., fl2 = sin(uT * 5. + sd + E.z * 7.) * .3;
    s = .3; q = vec3(.22 - u * .08, -.05 - u * .03 * r, sd * (.03 + u * .08 * (1. + fl2))); a = .25; sz = .75; }
  else if (abs(v) > .5) { s = .1; q = vec3(.36, .08, v * .04); a = .9; sz = 1.6 + ex; col = uHi; }   // yeux
  else { s = 0.; q = vec3(.5 + u * .03, -.02, 0.); a = .5; sz = .9; }                                   // museau
  q.z += amp * s * s * sin(ph - s * 4.) + E.y * .08 * s * s;
`,
    };

    // Poisson-clown stylisé : corps rond, trois bandes lumineuses, nageoires
    // arrondies, pectorales qui battent vite ; à la frappe, il file vers la barre.
    SP.clown = {
        label: 'Poisson-clown', max: 6, def: 4, scale: [.32, .4], speed: .5, depth: [-2, 1], freq: 9, ymax: .3,
        dart: .9, ring: 1.15, below: .55, agil: 2.2,
        tpl(rnd) {
            const T = [];
            for (let m = 0; m < 8; m++) for (let i = 0; i < 18; i++) T.push([0, .03 + i / 17 * .9, (m + .5) / 8]);
            for (let b = 0; b < 3; b++) for (let i = 0; i < 36; i++) T.push([1, i / 36, b]);
            for (let i = 0; i < 50; i++) T.push([2, i / 49, 0]);
            for (let i = 0; i < 20; i++) T.push([2, rnd(), 1]);
            for (let i = 0; i < 30; i++) T.push([3, i / 29, 0]);
            for (let r = 0; r < 6; r++) for (let i = 0; i < 6; i++) T.push([4, (i + 1) / 6, r / 5]);
            for (const sd of [-1, 1]) for (let i = 0; i < 20; i++) T.push([5, i / 19, sd]);
            T.push([6, 0, -1], [6, 0, 1]);
            return T;
        },
        pre: `float clH(float s){ return .3 * pow(sin(3.1416 * pow(clamp(s, 0., 1.), .85)), .7); }`,
        body: `
  float fl = X.x, amp = .06 + .03 * E.w;
  if (kind < .5) {                                  // coque
    s = u; float th = v * 6.2832, top = .5 + .5 * cos(th);
    q = vec3(.5 - s, cos(th) * clH(s), sin(th) * clH(s) * .45); a = .16 + .14 * top; sz = .9; col = mix(hue, uHi, .1 * top); }
  else if (kind < 1.5) {                            // trois bandes lumineuses
    s = (v < .5 ? .2 : v < 1.5 ? .5 : .8) + (aR - .5) * .05; float th = u * 6.2832;
    q = vec3(.5 - s, cos(th) * clH(s) * 1.03, sin(th) * clH(s) * .47);
    a = .45 + .45 * fl; sz = 1.1 + .5 * fl; col = mix(uHi, hue, .15); }
  else if (kind < 2.5) {                            // dorsale arrondie en deux bosses
    s = .2 + u * .55; float h = .1 * sin(3.1416 * (s - .2) / .55) * (s < .45 ? .75 : 1.15);
    q = vec3(.5 - s, clH(s) + h * (v < .5 ? 1. : aR), 0.); a = v < .5 ? .38 : .12; sz = .85; }
  else if (kind < 3.5) {                            // anale arrondie
    s = .58 + u * .2; q = vec3(.5 - s, -clH(s) - .08 * sin(3.1416 * u), 0.); a = .35; sz = .85; }
  else if (kind < 4.5) {                            // caudale ronde
    float an = (v - .5) * 1.6; s = 1. + u * .2;
    q = vec3(-.47 - cos(an) * .17 * u, sin(an) * .19 * u, 0.); a = .2 + .25 * u; sz = .85; }
  else if (kind < 5.5) {                            // pectorales vibrantes
    float sd = sign(v); s = .25;
    q = vec3(.25 - u * .08, -.04 + (fract(aR * 5.) - .5) * .06, sd * (.1 + u * .09 * (.6 + .4 * sin(uT * 14. + sd)))); a = .25; sz = .8; }
  else { s = .05; q = vec3(.4, .07, v * .07); a = .9; sz = 1.5 + ex; col = uHi; }               // yeux
  q.z += amp * (.1 + s * s) * sin(ph - s * 4.5) + E.y * .1 * s * s;
`,
    };

    // Poisson-lune (môle) : grand disque, dorsale et anale hautes qui godillent,
    // clavus festonné ; des taches s'allument à la frappe.
    SP.lune = {
        label: 'Poisson-lune', max: 2, def: 1, scale: [1.1, 1.3], speed: .17, depth: [-4.5, -2], freq: 1.7, ymax: .2,
        ring: 2.1, below: 1.3, back: 2.2,
        tpl(rnd) {
            const T = [];
            for (let i = 0; i < 160; i++) T.push([0, i / 160, 0]);
            for (const k of [.3, .55, .8]) for (let i = 0; i < 70; i++) T.push([1, i / 70, k]);
            for (const kd of [2, 3]) for (let r = 0; r < 7; r++) for (let i = 0; i < 12; i++) T.push([kd, (i + 1) / 12, r / 6]);
            for (let i = 0; i < 60; i++) T.push([4, i / 59, 0]);
            T.push([5, 0, -1], [5, 0, 1]);
            for (let i = 0; i < 8; i++) T.push([5, i / 8, 0]);
            for (const sd of [-1, 1]) for (let i = 0; i < 10; i++) T.push([5, i / 9, sd * 2]);
            for (let i = 0; i < 80; i++) T.push([6, rnd(), rnd()]);
            return T;
        },
        pre: `vec2 mol(float th){ vec2 p = vec2(.48 * cos(th), .42 * sin(th)); p.x = max(p.x, -.44); return p; }`,
        body: `
  float fl = X.x, sw = sin(ph);
  if (kind < .5) { vec2 c = mol(u * 6.2832); q = vec3(c, 0.); a = .42; sz = 1.1; col = mix(hue, uHi, .3); }        // contour
  else if (kind < 1.5) {                            // courbes du corps bombé (deux faces)
    vec2 c = mol(u * 6.2832) * v; q = vec3(c, (aR > .5 ? 1. : -1.) * .12 * sqrt(max(0., 1. - v * v))); a = .16 + .12 * v; sz = .9; }
  else if (kind < 3.5) {                            // dorsale (2) et anale (3) hautes qui godillent
    float up = kind < 2.5 ? 1. : -1.;
    vec2 b0 = vec2(-.38 + v * .2, up * (.36 - v * .04)), tip = vec2(-.42 + v * .1, up * (.98 - abs(v - .5) * .12));
    vec2 pt = mix(b0, tip, u);
    q = vec3(pt.x, pt.y * (1. - .12 * abs(sw) * u), up * sw * .32 * u); a = .3 + .15 * (1. - abs(v - .5)); sz = .9; col = mix(hue, uHi, .25); }
  else if (kind < 4.5) {                            // clavus festonné
    float y = (u * 2. - 1.) * .36;
    q = vec3(-.45 - .07 * abs(sin(u * 3.1416 * 7.)), y, sin(uT * 2. + u * 8.) * .02); a = .35; sz = .95; }
  else if (kind < 5.5) {
    if (abs(v) < .5) { float th = u * 6.2832; q = vec3(.47, cos(th) * .025, sin(th) * .025); a = .4; sz = .8; }      // bouche
    else if (abs(v) < 1.5) { q = vec3(.3, .1, v * .06); a = .9; sz = 1.6 + ex; col = uHi; }                      // yeux
    else { float sd = sign(v); q = vec3(.12 - u * .05, -.02, sd * (.07 + u * .08) * (1. + .3 * sin(uT * 3.))); a = .3; sz = .8; } } // pectorales
  else {                                            // taches marbrées
    q = vec3(mol(u * 6.2832) * sqrt(v) * .88, (aR > .5 ? 1. : -1.) * .1);
    float tw = .5 + .5 * sin(uT * .8 + aR * 30.); a = .1 + .15 * tw + .6 * fl * aR; sz = 1.3 + fl; col = mix(hue, uHi, .3 + .5 * fl); }
`,
    };

    // Hippocampe : corps droit en anneaux, tête en museau tubulaire, couronne,
    // queue enroulée en spirale, dorsale qui vibre ; il se retourne vers la barre.
    SP.hippo = {
        label: 'Hippocampe', max: 4, def: 2, scale: [.55, .65], speed: .12, depth: [-1.5, 1.2], freq: 3, ymax: 0,
        look: 1.8, bob: .12, ring: 1.25, below: .45, back: .2, agil: .8,
        tpl() {
            const T = [];
            for (let k = 0; k < 14; k++) for (let i = 0; i < 14; i++) T.push([0, i / 14, k / 13]);
            for (let i = 0; i < 110; i++) T.push([1, i / 109, 0]);
            for (let i = 0; i < 30; i++) T.push([2, i / 29, 0]);
            for (let i = 0; i < 30; i++) T.push([2, i / 30, 1]);
            for (let i = 0; i < 14; i++) T.push([3, i / 13, 0]);
            for (let r = 0; r < 8; r++) for (let i = 0; i < 6; i++) T.push([4, (i + 1) / 6, r / 7]);
            for (const sd of [-1, 1]) for (let i = 0; i < 8; i++) T.push([5, i / 7, sd]);
            T.push([6, 0, -1], [6, 0, 1]);
            return T;
        },
        pre: `
vec3 hipSpine(float t){ return vec3(.04 * sin(t * 3.) + .06 * sin(3.1416 * t) - .03, .3 - t * .62, 0.); }
float hipR(float t){ return .04 + .055 * sin(3.1416 * (t * .85 + .1)); }`,
        body: `
  roll = 0.; qv = .008;
  float cu = 1. + .3 * ex, sway = sin(ph) * .04;
  if (kind < .5) {                                  // anneaux du tronc
    float t = v, th = u * 6.2832, r = hipR(t); vec3 c = hipSpine(t);
    q = c + vec3(cos(th) * r + .02 * sin(3.1416 * t), 0., sin(th) * r * .8);
    a = .22 + .14 * cos(th); sz = .9; col = mix(hue, uHi, .15 + .2 * cos(th)); }
  else if (kind < 1.5) {                            // queue : descend puis s'enroule vers l'avant
    float w = u; vec3 b = hipSpine(1.);
    vec2 c;
    if (w < .3) c = vec2(b.x - .02 * w, b.y - w / .3 * .16);
    else { float f = (w - .3) / .7, an = 3.1416 + f * 4.6 * cu, R = .085 * (1. - .78 * f);
           c = vec2(b.x - .006 + .085 + cos(an) * R, b.y - .16 + sin(an) * R + .0); }
    float r = .016 * (1. - .7 * w); float th = aR * 6.2832;
    q = vec3(c.x + sway * w, c.y, 0.) + vec3(cos(th) * r, 0., sin(th) * r);
    a = .35; sz = .85; col = mix(hue, uHi, .2); }
  else if (kind < 2.5) {
    if (v < .5) {                                   // museau tubulaire
      float th = aR * 6.2832; q = mix(vec3(.08, .37, 0.), vec3(.27, .32, 0.), u) + vec3(0., cos(th), sin(th)) * .017; a = .35; sz = .85; }
    else { float th = u * 6.2832; q = vec3(.04 + cos(th) * .075, .38 + sin(th) * .06, 0.); a = .3; sz = .85; } }  // tête
  else if (kind < 3.5) { q = vec3(.0 + (u - .5) * .06, .44 + .05 * fract(aR * 3.), 0.); a = .4; sz = .9; col = mix(hue, uHi, .4); } // couronne
  else if (kind < 4.5) {                            // dorsale vibrante sur le dos
    float t = .35 + v * .2; vec3 c = hipSpine(t) - vec3(hipR(t), 0., 0.);
    q = c + vec3(-u * .08, (v - .5) * .02 * u, sin(uT * 18. + v * 4.) * .03 * u); a = .3; sz = .75; col = mix(hue, uHi, .35); }
  else if (kind < 5.5) { float sd = sign(v); q = vec3(.0 - u * .04, .3 + u * .02, sd * (.05 + u * .03 * (1. + sin(uT * 16. + sd)))); a = .3; sz = .75; } // pectorales
  else { q = vec3(.08, .39, v * .035); a = .9; sz = 1.5 + ex; col = uHi; }                                      // yeux
  q.x += sway * (.3 - q.y);
`,
    };

    // Poisson-lanterne (baudroie des abysses) : grosse tête, gueule hérissée de
    // dents, corps sombre, leurre lumineux au bout de l'illicium qui s'allume à chaque lettre.
    SP.lanterne = {
        label: 'Poisson-lanterne', max: 4, def: 3, scale: [.6, .75], speed: .2, depth: [-4, -1], freq: 3, ymax: .25,
        lure: true, ring: 1.6, below: 1.1, back: 1.6,
        tpl(rnd) {
            const T = [];
            for (let m = 0; m < 8; m++) for (let i = 0; i < 20; i++) T.push([0, .02 + i / 19 * .94, (m + .5) / 8]);
            for (let i = 0; i < 30; i++) T.push([1, i / 29, 1]);
            for (let i = 0; i < 34; i++) T.push([1, i / 33, -1]);
            for (const sd of [-1, 1]) for (let k = 0; k < 10; k++) for (let i = 0; i < 4; i++) T.push([1, k / 9 + i * .001, sd * 2 + (i / 4) * sd * .9]);
            for (const sd of [-1, 1]) for (let i = 0; i < 12; i++) T.push([1, i / 11, sd * 4]);
            for (let i = 0; i < 40; i++) T.push([2, i / 39, 0]);
            for (let i = 0; i < 40; i++) T.push([3, rnd(), 0]);
            for (let i = 0; i < 8; i++) T.push([3, rnd(), 1]);
            for (let i = 0; i < 20; i++) T.push([4, i / 19, 0]);
            for (let r = 0; r < 5; r++) for (let i = 0; i < 6; i++) T.push([4, (i + 1) / 6, 1 + r / 4]);
            for (const sd of [-1, 1]) for (let i = 0; i < 10; i++) T.push([4, i / 9, sd * 3]);
            for (let i = 0; i < 30; i++) T.push([5, rnd(), rnd()]);
            T.push([6, 0, -1], [6, 0, 1]);
            return T;
        },
        pre: `
float lanH(float s){ return .3 * pow(sin(3.1416 * pow(clamp(s, 0., 1.), .55)), 1.1); }
vec3 lureEnd(float t){ return vec3(.66 + .02 * sin(t * .7), .38 + .03 * sin(t * .9), .01 * sin(t * .6)); }`,
        body: `
  float fl = X.x, glow = .5 + .5 * sin(uT * 1.3 + E.z * 6.), amp = .04 + .03 * E.w;
  hue = mix(uB, uA, .4); col = hue;
  if (kind < .5) {                                  // corps sombre
    s = u; float th = v * 6.2832, r = lanH(s);
    q = vec3(.5 - s, cos(th) * r + .03 * (1. - s), sin(th) * r * .8); a = .07 + .07 * (.5 + .5 * cos(th)); sz = .9; }
  else if (kind < 1.5) {                            // gueule : lèvres, dents, commissures
    float th = u * 3.1416, av = abs(v); s = 0.;
    if (av < 1.5 && v > 0.) { q = vec3(.5 + .02 * sin(th), .07, cos(th) * .2); a = .32; sz = .85; }
    else if (av < 1.5) { q = vec3(.55, -.16 + .03 * sin(th), cos(th) * .22); a = .32; sz = .85; }
    else if (av < 3.5) {                            // dents (haut v ≈ +2…, bas v ≈ -2…)
      float up = v > 0. ? 1. : -1., l = (av - 2.) / .9, ang = u * 3.1416;
      q = up > 0. ? vec3(.5, .07 - l * .05, cos(ang) * .19) : vec3(.55, -.15 + l * .07, cos(ang) * .21);
      a = .45; sz = .7; col = mix(hue, uHi, .5); }
    else { float sd = sign(v); q = mix(vec3(.28, -.04, sd * .18), vec3(.52, -.04, sd * .21), u); a = .25; sz = .8; } }
  else if (kind < 2.5) {                            // illicium
    vec3 p0 = vec3(.32, .28, 0.), c = vec3(.45, .62, 0.), p1 = lureEnd(uT);
    q = mix(mix(p0, c, u), mix(c, p1, u), u); a = .3; sz = .7; }
  else if (kind < 3.5) {                            // leurre (esca)
    vec3 d = normalize(vec3(sin(aR * 40.), cos(aR * 23.), sin(aR * 61.)) + 1e-3);
    float lit = .35 + .25 * glow + 1.3 * fl;
    if (v < .5) { q = lureEnd(uT) + d * .03 * u; a = .55 * lit; sz = 1.4 + 1.6 * fl + u; col = mix(uHi, uB, .2); }
    else { q = lureEnd(uT) + d * .01; a = (.05 + .2 * fl) * lit; sz = 7. + 9. * fl; col = mix(uHi, uB, .4); } }
  else if (kind < 4.5) {
    if (v < .5) { s = .55 + u * .15; q = vec3(.5 - s, lanH(s) + .05 * sin(3.1416 * u), 0.); }                 // dorsale
    else if (v < 2.5) { float an = (v - 1.5) * 1.2; s = 1. + u * .2; q = vec3(-.5 - cos(an) * .14 * u, sin(an) * .14 * u, 0.); } // caudale
    else { float sd = sign(v); s = .4; q = vec3(.12 - u * .07, -.08, sd * (.2 + u * .07)); }                    // pectorales
    a = .2; sz = .75; }
  else if (kind < 5.5) {                            // photophores
    s = .2 + u * .6; float th = v * 6.2832;
    q = vec3(.5 - s, cos(th) * lanH(s), sin(th) * lanH(s) * .8) * 1.01;
    a = .15 + .25 * (.5 + .5 * sin(uT * 2. + aR * 20.)); sz = 1.; col = mix(uHi, hue, .3); }
  else { s = .2; q = vec3(.36, .12, v * .12); a = .5; sz = 1.2; col = uHi; }                                   // yeux
  q.z += amp * s * s * sin(ph - s * 4.) + E.y * .08 * s * s;
`,
    };

    // Requin (petit requin de récif) : fuselé, première dorsale triangulaire,
    // longues pectorales, caudale hétérocerque, fentes branchiales ; nage continue.
    SP.requin = {
        label: 'Requin', max: 3, def: 2, scale: [1.3, 1.5], speed: .85, depth: [-4.5, -1.5], freq: 3.4, ymax: .2,
        cruise: true, dart: .5, ring: 2.3, below: .9, back: 2.4, agil: .7,
        tpl() {
            const T = [];
            for (let m = 0; m < 8; m++) for (let i = 0; i < 30; i++) T.push([0, .01 + i / 29 * .98, (m + .5) / 8]);
            for (let i = 0; i < 60; i++) T.push([1, i / 60, 0]);
            for (const sd of [-1, 1]) for (let i = 0; i < 45; i++) T.push([2, i / 45, sd]);
            for (let e = 0; e < 4; e++) for (let i = 0; i < 18; i++) T.push([3, i / 17, e]);
            for (let e = 0; e < 4; e++) for (let i = 0; i < 15; i++) T.push([4, i / 15, e]);
            for (const sd of [-1, 1]) for (let g = 0; g < 5; g++) for (let i = 0; i < 4; i++) T.push([5, i / 3, sd * (1 + g)]);
            T.push([6, 0, -1], [6, 0, 1]);
            return T;
        },
        pre: `
float shH(float s){ return .085 * pow(sin(3.1416 * pow(clamp(s, 0., 1.), .62)), .9) * (1. - .55 * smoothstep(.7, 1., s)); }
vec2 tri(vec2 A, vec2 T, vec2 C, float u){ float e = u * 3.; return e < 1. ? mix(A, T, e) : e < 2. ? mix(T, C, e - 1.) : mix(C, A, e - 2.); }`,
        body: `
  float amp = .04 + .03 * E.w;
  if (kind < .5) {                                  // corps fuselé
    s = u; float th = v * 6.2832, r = shH(s), top = .5 + .5 * cos(th);
    q = vec3(.5 - s, cos(th) * r - .01, sin(th) * r * .95); a = .13 + .17 * top; sz = .9; col = mix(hue, uHi, .1 + .2 * top); }
  else if (kind < 1.5) {                            // première dorsale
    s = .4; q = vec3(tri(vec2(.2, shH(.3)), vec2(.03, shH(.38) + .17), vec2(.04, shH(.46)), u), 0.); a = .38; sz = .9; col = mix(hue, uHi, .3); }
  else if (kind < 2.5) {                            // pectorales longues
    float sd = sign(v), e = u * 3.; s = .3;
    vec3 A = vec3(.22, -.05, .06), Tp = vec3(.02, -.17, .26), C = vec3(.12, -.06, .07);
    vec3 pt = e < 1. ? mix(A, Tp, e) : e < 2. ? mix(Tp, C, e - 1.) : mix(C, A, e - 2.);
    q = vec3(pt.x, pt.y, pt.z * sd); a = .3; sz = .85; }
  else if (kind < 3.5) {                            // caudale hétérocerque
    vec2 P0 = vec2(-.47, .03), Pu = vec2(-.74, .21), Pn = vec2(-.6, 0.), Pl = vec2(-.64, -.13), P1 = vec2(-.47, -.03);
    vec2 pt = v < .5 ? mix(P0, Pu, u) : v < 1.5 ? mix(Pu, Pn, u) : v < 2.5 ? mix(Pn, Pl, u) : mix(Pl, P1, u);
    s = 1. + (-.47 - pt.x) * 1.2; q = vec3(pt, 0.); a = .36; sz = .85; }
  else if (kind < 4.5) {                            // 2e dorsale, anale, pelviennes
    vec2 pt; float z = 0.;
    if (v < .5) { pt = tri(vec2(-.2, shH(.7)), vec2(-.27, shH(.74) + .05), vec2(-.25, shH(.76)), u); s = .74; }
    else if (v < 1.5) { pt = tri(vec2(-.22, -shH(.72)), vec2(-.29, -shH(.76) - .045), vec2(-.27, -shH(.78)), u); s = .76; }
    else { pt = tri(vec2(-.08, -shH(.6)), vec2(-.15, -shH(.62) - .05), vec2(-.13, -shH(.64)), u); z = (v < 2.5 ? -1. : 1.) * .04; s = .62; }
    q = vec3(pt, z); a = .3; sz = .8; }
  else if (kind < 5.5) {                            // fentes branchiales
    float sd = sign(v), g = abs(v) - 1.; s = .2;
    q = vec3(.3 - g * .022, -.035 + u * .06, sd * .062); a = .28; sz = .75; }
  else { s = .06; q = vec3(.42, .02, v * .045); a = .9; sz = 1.4 + ex; col = uHi; }                            // yeux
  q.z += amp * (.05 + s * s) * sin(ph - s * 4.) + E.y * .1 * s * s;
`,
    };

    // Tortue de mer : carapace bombée à écailles, longues nageoires avant qui
    // battent comme des ailes, petites palettes arrière ; lève la tête à la frappe.
    SP.tortue = {
        label: 'Tortue de mer', max: 2, def: 1, scale: [.9, 1], speed: .3, depth: [-3.5, -.5], freq: 1.6, ymax: .25,
        ring: 1.9, below: 1.2, back: 1.4,
        tpl(rnd) {
            const T = [];
            for (let i = 0; i < 90; i++) T.push([0, i / 90, 0]);
            for (let i = 0; i < 30; i++) T.push([1, i / 29, 0]);
            for (let k = 1; k <= 4; k++) for (let i = 0; i < 20; i++) T.push([1, i / 19, k]);
            for (const k of [5, 6]) for (let i = 0; i < 25; i++) T.push([1, i / 24, k]);
            for (let i = 0; i < 120; i++) T.push([2, rnd(), rnd()]);
            for (let m = 0; m < 12; m++) for (let i = 0; i < 6; i++) T.push([3, m / 12, (i + .5) / 6]);
            T.push([3, 0, 2], [3, 0, 3]);
            for (const sd of [-1, 1]) {
                for (let i = 0; i < 35; i++) T.push([4, i / 34, sd * 1]);
                for (let i = 0; i < 35; i++) T.push([4, i / 34, sd * 1.5]);
                for (let e = 2; e <= 4; e++) for (let i = 0; i < 12; i++) T.push([4, i / 11, sd * e]);
            }
            for (const sd of [-1, 1]) for (let i = 0; i < 20; i++) T.push([5, i / 19, sd]);
            for (let i = 0; i < 8; i++) T.push([6, i / 7, 0]);
            return T;
        },
        pre: `float dome(vec2 p){ vec2 k = p / vec2(.3, .23); return .13 * sqrt(max(1. - dot(k, k), 0.)); }`,
        body: `
  roll = .55 * (D.x < 0. ? -1. : 1.) + E.y * .2; qv = .008;
  float lift = X.x, flap = sin(ph) * .85 + .15;
  if (kind < .5) { float th = u * 6.2832; q = vec3(.3 * cos(th), 0., .23 * sin(th)); a = .42; sz = 1.05; col = mix(hue, uHi, .3); }  // bord
  else if (kind < 1.5) {                            // écailles : crête, arcs, lignes latérales
    vec2 p;
    if (v < .5) p = vec2(.27 - u * .54, 0.);
    else if (v < 4.5) { float xk = .2 - (v - 1.) * .13; p = vec2(xk + .02 * sin(u * 3.1416), (u * 2. - 1.) * .23 * sqrt(max(0., 1. - xk * xk / .09))); }
    else { float sd = v < 5.5 ? -1. : 1., x = .24 - u * .48; p = vec2(x, sd * .12 * sqrt(max(0., 1. - x * x / .09))); }
    q = vec3(p.x, dome(p) + .004, p.y); a = .3; sz = .85; col = mix(hue, uHi, .2); }
  else if (kind < 2.5) {                            // dôme diffus
    vec2 p = vec2(.3 * cos(u * 6.2832), .23 * sin(u * 6.2832)) * sqrt(v); q = vec3(p.x, dome(p), p.y); a = .07; sz = 1.2; }
  else if (kind < 3.5) {                            // tête (se lève à la frappe), yeux
    vec3 c = vec3(.37 + .02 * lift, .02 + .06 * lift, 0.);
    if (v > 1.5) { q = c + vec3(.04, .025, (v > 2.5 ? 1. : -1.) * .035); a = .9; sz = 1.4; col = uHi; }
    else { float th = u * 6.2832, l = v * 3.1416; q = c + vec3(-cos(l) * .075, sin(th) * sin(l) * .045, cos(th) * sin(l) * .05); a = .3; sz = .85; } }
  else if (kind < 4.5) {                            // nageoires avant : pales qui battent
    float sd = sign(v), e = abs(v), t = u;
    vec3 lead = vec3(.14 - t * .24 + .06 * sin(3.1416 * t), 0., .2 + t * .46);
    float ch = .1 * sin(3.1416 * pow(t, .7));
    vec3 pt = e < 1.25 ? lead : e < 1.75 ? lead - vec3(ch, 0., 0.) : lead - vec3(ch * (e - 1.) / 4., 0., 0.);
    float zz = pt.z - .2, f2 = flap * (1. + .3 * lift);
    pt.y += zz * sin(f2); pt.z = .2 + zz * cos(f2);
    q = vec3(pt.x, pt.y, pt.z * sd); a = e < 1.75 ? .4 : .16; sz = .9; col = mix(hue, uHi, .25); }
  else if (kind < 5.5) { float sd = sign(v); q = vec3(-.26 - u * .1, -.01, sd * (.14 + u * .08 + .03 * sin(uT * 2. + u))); a = .3; sz = .85; } // palettes arrière
  else { q = vec3(-.31 - u * .08, 0., 0.); a = .25; sz = .8; }                                              // queue
`,
    };

    // Régalec (poisson-ruban) : long ruban ondulant, crête de filaments sur la
    // tête, dorsale continue ; à la frappe, une vague de lumière court de la tête à la queue.
    SP.ruban = {
        label: 'Régalec (ruban)', max: 3, def: 2, scale: [2.2, 2.6], speed: .3, depth: [-4, -1.5], freq: 2.2, ymax: .2,
        ring: 2.2, below: 1.5, back: 2,
        tpl(rnd) {
            const T = [];
            for (const v of [-1, 1]) for (let i = 0; i < 120; i++) T.push([0, i / 119, v]);
            for (let i = 0; i < 120; i++) T.push([1, rnd(), rnd()]);
            for (let i = 0; i < 80; i++) for (const v of [0, 1]) T.push([2, i / 79, v]);
            for (let k = 0; k < 6; k++) for (let i = 0; i < 12; i++) T.push([3, (i + 1) / 12, k]);
            T.push([4, 0, -1], [4, 0, 1]);
            return T;
        },
        pre: '',
        body: `
  roll = .9 * (D.x < 0. ? -1. : 1.); qv = .005;
  float fl = X.x; s = u;
  float h = .028 * (1. - .6 * s) + .005, w = .07 * (.3 + s) * sin(ph - s * 9.);
  float run = fl * exp(-pow((s - (1. - fl)) * 7., 2.));
  if (kind < .5) { q = vec3(.5 - s, v * h, w); a = .32; sz = .9; col = mix(hue, uHi, .3); }                     // bords
  else if (kind < 1.5) { q = vec3(.5 - s, (v * 2. - 1.) * h, w); a = .08; sz = 1.2; }                            // membrane
  else if (kind < 2.5) {                            // dorsale continue
    float rl = .035 * (1. - .5 * s) * (1. + .5 * sin(uT * 3. + s * 40.));
    q = vec3(.5 - s - v * .01, h + v * rl, w); a = .24 * (1. - .5 * v); sz = .75; col = mix(hue, uHi, .4); }
  else if (kind < 3.5) {                            // crête de la tête
    s = .02 + v * .015; float k = v;
    q = vec3(.48 - k * .015 - u * .22, .03 + u * (.1 + .03 * k) + .02 * sin(uT * 1.5 + u * 4. + k), .07 * .3 * sin(ph) + .02 * sin(uT + k + u * 3.));
    a = .4 * (1. - .5 * u); sz = .85; col = mix(uHi, hue, .3); }
  else { s = 0.; q = vec3(.49, .008, v * .012); a = .8; sz = 1.2; col = uHi; }                                     // yeux
  col = mix(col, uHi, min(1., run)); a += run * .5; sz += run;
`,
    };

    for (const id in SP) SP[id].per = SP[id].tpl(Math.random).length;

    // Population → nombre d'individus par espèce ; le banc prend le reste du budget.
    // Téléphone : au plus 3 espèces en plus des sardines et des raies, et au
    // moins 16 sardines (on retire alors d'abord une raie, puis des individus).
    const PHONE_SPECIES = 3, PHONE_SCHOOL_MIN = 16;
    function plan(pop) {
        const n = {}; let kinds = 0;
        for (const id in SP) {
            const sp = SP[id];
            if (sp.school) continue;
            n[id] = clamp(pop[id] | 0, 0, sp.max);
            if (phone && n[id] && !sp.path && ++kinds > PHONE_SPECIES) n[id] = 0;
        }
        const school = () => {
            let used = SNOW;
            for (const id in n) if (id !== 'sardine') used += n[id] * SP[id].per;
            return pop.sardine === false ? 0 : clamp(Math.floor((BUDGET - used) / (SP.sardine.per * B)) * B, 0, SCHOOL_MAX);
        };
        if (phone && pop.sardine !== false) {
            while (school() < PHONE_SCHOOL_MIN) {
                let worst = null;                          // l'espèce la plus coûteuse perd un individu
                for (const id in n) if (id !== 'sardine' && n[id] && (!worst || SP[id].per > SP[worst].per)) worst = id;
                if (!worst) break;
                n[worst]--;
            }
        }
        n.sardine = school();
        return n;
    }
    // Populations prêtes (le banc complète toujours le budget).
    const POPS = {
        banc: { label: 'Banc', sardine: true, manta: 2 },
        recif: { label: 'Récif varié', sardine: true, ange: 3, clown: 4, hippo: 2, tortue: 1, manta: 1 },
        abysses: { label: 'Abysses', sardine: true, lanterne: 3, ruban: 2, manta: 1, deep: true },
        large: { label: 'Grand large', sardine: true, requin: 3, tortue: 2, lune: 1, manta: 2 },
    };
    const POP_KEY = 'nyx.recif.pop', LAST_KEY = 'nyx.recif.last', DEFAULT_POP = 'recif';
    const store = (k, v) => { try { if (v === undefined) return localStorage.getItem(k); localStorage.setItem(k, v); } catch (_) { /* stockage indisponible */ } return null; };
    // « Surprise » : une population prête tirée au hasard, différente de la dernière montrée.
    function surprise() {
        const last = store(LAST_KEY), names = Object.keys(POPS).filter(k => k !== last);
        const k = names[Math.floor(Math.random() * names.length)];
        store(LAST_KEY, k);
        return k;
    }
    // Choix enregistré : nom d'une population prête, « surprise », ou espèces cochées (JSON).
    function savedChoice() { return store(POP_KEY) || DEFAULT_POP; }
    function resolvePop(v) {
        if (v === 'surprise') return POPS[surprise()];
        if (POPS[v]) return POPS[v];
        if (v && typeof v === 'object') return v;
        try { const o = JSON.parse(v); if (o && typeof o === 'object') return o; } catch (_) { /* valeur illisible */ }
        return POPS[DEFAULT_POP];
    }
    const savedPop = () => resolvePop(savedChoice());
    NT.recif = {
        POPS,
        species: () => Object.keys(SP).map(id => ({ id, label: SP[id].label, def: SP[id].school ? 1 : SP[id].def, per: SP[id].per, school: !!SP[id].school })),
        plan: pop => plan(typeof pop === 'string' ? POPS[pop] || POPS[DEFAULT_POP] : pop),
        budget: BUDGET,
        choice: savedChoice,
        // Nom d'une population prête, « surprise », ou { sardine: bool, <espèce>: nombre, deep?: bool }.
        // Enregistré, et appliqué tout de suite si le Récif est affiché.
        set(pop) {
            store(POP_KEY, typeof pop === 'string' ? pop : JSON.stringify(pop));
            const p = resolvePop(pop), sc = NT.current() === 'recif' && NT.stage3d.scene;
            return sc && sc.setPopulation ? sc.setPopulation(p) : plan(p);
        },
    };
    // Pastilles du sélecteur d'ambiance (picker.js) sous la vignette du Récif.
    const OPTIONS = {
        label: 'Population',
        items: [...Object.keys(POPS).map(id => ({ id, label: POPS[id].label })), { id: 'surprise', label: 'Surprise' }],
        get: () => { const c = savedChoice(); return POPS[c] || c === 'surprise' ? c : null; },
        set: id => { NT.recif.set(id); },
    };

    NT.scene3d({
        id: 'recif', name: 'Récif lumineux', seed: 23, options: OPTIONS,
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
            const { gl, K, M, G, rnd } = S;
            const ez = (dt, k) => 1 - Math.exp(-dt * k);
            const f32 = n => new Float32Array(n);
            const NF = SCHOOL_MAX;
            // État du banc (tableaux typés, aucune allocation par image).
            const px = f32(NF), py = f32(NF), pz = f32(NF), vx = f32(NF), vy = f32(NF), vz = f32(NF);
            const hx = f32(NF), hy = f32(NF), hz = f32(NF), ax = f32(NF), ay = f32(NF), az = f32(NF);
            const ph = f32(NF), ex = f32(NF), bend = f32(NF), tch = f32(NF), vari = f32(NF), sc = f32(NF), ring = f32(NF * 3);
            const W3 = f32(3);
            return {
                fog: new Float32Array([5.5, .1, .14]),
                bg: S.bgParams({ glow: new Float32Array([.15, 1.05, .9, .2]), glowRole: 'b', fx: new Float32Array([.15, 0, 0, 0]), grad: new Float32Array([-1, 1.1]) }),
                CAMZ: 8, fov: .8, time: 0,
                uF: f32(NF * 4), uD: f32(NF * 4), uE: f32(NF * 4), uX: f32(NF * 4), vF: [], vD: [], vE: [], vX: [],
                sp: {}, n: {}, ns: 0, deep: false,
                // Captures en gros plan : pin = position de la raie 0 (pinRoll = gîte) ;
                // pose = { id, x, y, z, dx, dz } : le premier individu d'une espèce posé là.
                pin: null, pinRoll: 0, pose: null,
                rip: new Float32Array([0, 0, 0, 99]), uPul: new Float32Array([0, 0, 0, 99, 0, 0, 0, 99, 0, 0, 0, 99, 0, 0, 0, 99]), pulseN: 0,
                bar: new Float32Array([0, 1.5, BARZ, 0]), bx: 0, by: 0, barOk: false, rectDirty: true, rectAge: 0,
                focused: false, focusK: 0, orbitA: 0, wasDown: false,
                suck: 0, suckPhase: '', suckT: 0, keys: 0,
                input: null, form: null, on: null,
                build() {
                    for (let b = 0; b < NF / B; b++) {
                        const r = [b * B * 4, (b + 1) * B * 4];
                        this.vF.push(this.uF.subarray(...r)); this.vD.push(this.uD.subarray(...r));
                        this.vE.push(this.uE.subarray(...r)); this.vX.push(this.uX.subarray(...r));
                    }
                    // Banc initial : un nuage aligné, puis 6 s simulées (image fixe
                    // du mouvement réduit = un vrai banc).
                    for (let i = 0; i < NF; i++) {
                        px[i] = (rnd() - .5) * 3; py[i] = (rnd() - .5) * 1.4 - .4; pz[i] = (rnd() - .5) * 2 - 1;
                        vx[i] = .6 + rnd() * .2; vy[i] = (rnd() - .5) * .1; vz[i] = (rnd() - .5) * .2;
                        hx[i] = 1; hy[i] = 0; hz[i] = 0; ph[i] = rnd() * TAU;
                        vari[i] = rnd() < .2 ? .55 + rnd() * .45 : rnd() * .35;
                        sc[i] = (.3 + rnd() * .1) * (phone ? 1.1 : 1);
                        const a = i / NF * TAU * 7.3;
                        ring[i * 3] = .8 + rnd() * .45; ring[i * 3 + 1] = (rnd() - .5) * .8; ring[i * 3 + 2] = a;
                    }
                    this.setPopulation(savedPop());
                    this.fov = S.portrait ? 1 : .8;
                    for (let k = 0; k < 180; k++) { this.time += 1 / 30; this.step(1 / 30, null); this.stepAll(1 / 30); }

                    // ── Neige marine + bokeh proches.
                    this.sprog = K.program(G.COMMON + `
uniform vec4 uRip, uPul[4];
float wave(vec3 p, vec4 r, float v){ float d = length(p - r.xyz); return exp(-pow((d - r.w * v) * 2.2, 2.)) * exp(-r.w * .75); }
attribute vec4 aS;
void main(){
  vec3 p = vec3((aS.x - .5) * 11., mod(aS.y * 14. - uT * (.04 + .07 * aS.w), 14.) - 7., -8. + aS.z * 13.);
  p.x += sin(uT * .2 + aS.w * 30.) * .25; p.z += cos(uT * .17 + aS.w * 20.) * .2;
  float tw = .5 + .5 * sin(uT * .9 + aS.w * 50.), big = step(.975, aS.w);
  float ring = wave(p, uRip, 2.6) + (wave(p, uPul[0], ${PULSE_V.toFixed(2)}) + wave(p, uPul[1], ${PULSE_V.toFixed(2)}) + wave(p, uPul[2], ${PULSE_V.toFixed(2)}) + wave(p, uPul[3], ${PULSE_V.toFixed(2)})) * .8;
  emit(p, mix(.45 + tw * .5, 6., big) + ring * 2., mix(mix(uB, uHi, .5), uHi, min(1., ring)), mix(.2 + tw * .3, .05, big) + ring * .9); }`, G.FRAG_PT);
                    const d = new Float32Array(SNOW * 4);
                    for (let i = 0; i < SNOW * 4; i++) d[i] = rnd();
                    this.snow = K.mesh([['aS', K.buffer(d), 4]], SNOW);
                },

                // Maillage + programme d'une espèce, créés à sa première apparition.
                ensure(id) {
                    const sp = SP[id];
                    let st = this.sp[id];
                    if (st) return st;
                    const T = sp.tpl(rnd), D = [];
                    // Banc : rang d'abord (un préfixe = chaque poisson moins dense) ;
                    // autres : individu d'abord (un préfixe = les n premiers individus).
                    if (sp.school) { for (const [kd, u, v] of T) for (let f = 0; f < B; f++) D.push(f, kd, u, v, rnd()); }
                    else { for (let f = 0; f < B; f++) for (const [kd, u, v] of T) D.push(f, kd, u, v, rnd()); }
                    const data = new Float32Array(D), b = K.buffer(data);
                    st = this.sp[id] = {
                        mesh: K.mesh([['aD', b, 4, 20, 0], ['aR', b, 1, 20, 16]], data.length / 5),
                        prog: K.program(G.COMMON + RINGS + sp.pre + OPEN + sp.body + CLOSE(sp.boost || 1.7, phone ? 1.3 : 1), G.FRAG_PT),
                        uF: f32(B * 4), uD: f32(B * 4), uE: f32(B * 4), uX: f32(B * 4), ag: [],
                    };
                    return st;
                },
                // Nouvelle population : individus créés (une fois par changement), banc ajusté.
                setPopulation(pop) {
                    const n = this.n = plan(pop);
                    this.ns = n.sardine;
                    for (const id in SP) {
                        if (SP[id].school || !n[id]) continue;
                        const st = this.ensure(id);
                        st.ag.length = 0;
                        for (let i = 0; i < n[id]; i++) {
                            const sp = SP[id], g = { i, ph: rnd() * TAU, ex: 0, fl: 0, lk: 0, bend: 0, vari: rnd(),
                                sc: (sp.scale ? sp.scale[0] + rnd() * (sp.scale[1] - sp.scale[0]) : 1) * (phone ? 1.15 : 1),
                                x: 0, y: 0, z: 0, vx: 0, vy: 0, vz: 0, hx: rnd() < .5 ? 1 : -1, hy: 0, hz: 0, tx: 0, ty: 0, tz: 0, tt: 0 };
                            if (!sp.path) { this.wander(g, sp); g.x = g.tx; g.y = g.ty; g.z = g.tz; g.tt = 0; this.wander(g, sp); }
                            st.ag.push(g);
                        }
                        for (let i = n[id]; i < B; i++) st.uF[i * 4 + 3] = 0;
                    }
                    this.deep = !!pop.deep;
                    if (this.ns) this.ensure('sardine');
                    // Les lots vides du banc restent invisibles (taille 0).
                    for (let i = this.ns; i < NF; i++) this.uF[i * 4 + 3] = 0;
                    return n;
                },
                budget() {
                    const r = { neige: SNOW }; let t = SNOW;
                    for (const id in this.n) { r[id] = this.n[id] * SP[id].per; t += r[id]; }
                    r.total = t;
                    return r;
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
                    // Les poissons-lanternes allument leur leurre à chaque lettre.
                    for (const id in this.sp) if (SP[id].lure && this.n[id]) for (const g of this.sp[id].ag) g.fl = 1;
                },
                startSuck() { if (this.suckPhase !== 'in' && this.suckPhase !== 'hold') { this.suckPhase = 'in'; this.suckT = 0; } },
                endSuck() { if (this.suckPhase === 'in' || this.suckPhase === 'hold') { this.bloom(); this.suckPhase = 'out'; this.suckT = 0; } },
                // Le banc renaît de la barre : poissons replacés autour d'elle, élan vers l'extérieur.
                bloom() {
                    const b = this.bar;
                    for (let i = 0; i < this.ns; i++) {
                        let x = rnd() - .5, y = (rnd() - .5) * .5, z = rnd() - .5; const l = Math.hypot(x, y, z) || 1;
                        x /= l; y /= l; z /= l;
                        px[i] = b[0] + x * .3; py[i] = b[1] + y * .3; pz[i] = b[2] + z * .3;
                        vx[i] = x * 2; vy[i] = y * 2 - .3; vz[i] = z * 2; hx[i] = x; hy[i] = clamp(y, -.4, .4); hz[i] = z;
                        ex[i] = Math.max(ex[i], .6);
                    }
                },

                // Un pas du banc. P = pointeur (null pendant la pré-simulation).
                step(dt, P) {
                    if (dt <= 0) return;
                    const NS = this.ns;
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
                    for (let i = 0; i < NS; i++) {
                        let sx = 0, sy = 0, sz = 0, al = 0, aly = 0, alz = 0, cx = 0, cy = 0, cz = 0, n = 0;
                        const x = px[i], y = py[i], z = pz[i];
                        for (let j = 0; j < NS; j++) {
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
                        // Recherche : carrousel lent autour de la barre (anneau incliné).
                        if (fk > .001) {
                            const a = ring[i * 3 + 2] + this.orbitA, r = ring[i * 3];
                            // Portrait : anneau à plat sous la barre, jamais derrière le titre.
                            const ty = S.portrait ? b[1] - .75 + ring[i * 3 + 1] * .35 + Math.sin(a) * .15
                                : b[1] - .25 + ring[i * 3 + 1] * .6 - Math.sin(a) * .3;
                            const tx = b[0] + Math.cos(a) * rx * r, tz = b[2] + Math.sin(a) * rz * r;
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
                    for (let i = 0; i < NS; i++) {
                        vx[i] += ax[i] * dt; vy[i] += ay[i] * dt; vz[i] += az[i] * dt;
                        vy[i] *= Math.exp(-dt * .8);
                        let s = Math.hypot(vx[i], vy[i], vz[i]) + 1e-5;
                        const vmax = 1.15 + ex[i] * .7 + tch[i] * 1.6 + (this.suckPhase === 'out' ? 1 : 0), vmin = .4;
                        const ks = s > vmax ? vmax / s : s < vmin ? vmin / s : 1;
                        vx[i] *= ks; vy[i] *= ks; vz[i] *= ks; s *= ks;
                        px[i] += vx[i] * dt; py[i] += vy[i] * dt; pz[i] += vz[i] * dt;
                        const o = i * 4, H = this.heading(hx[i], hy[i], hz[i], vx[i] / s, vy[i] / s, vz[i] / s, kh, .4);
                        hx[i] = H[0]; hy[i] = H[1]; hz[i] = H[2];
                        bend[i] += (clamp(-H[3] / dt * .5, -1.5, 1.5) - bend[i]) * kb;
                        const sn = clamp((s - .4) / 1.2, 0, 1);
                        ph[i] = (ph[i] + dt * (7 + 10 * sn + 14 * ex[i])) % TAU;
                        ex[i] *= kx;
                        this.uF[o] = px[i]; this.uF[o + 1] = py[i]; this.uF[o + 2] = pz[i]; this.uF[o + 3] = sc[i];
                        this.uD[o] = hx[i]; this.uD[o + 1] = hy[i]; this.uD[o + 2] = hz[i]; this.uD[o + 3] = ph[i];
                        this.uE[o] = ex[i]; this.uE[o + 1] = bend[i]; this.uE[o + 2] = vari[i]; this.uE[o + 3] = sn;
                    }
                },
                // Cap lissé vers (tx, ty, tz) : jamais trop vertical (|y| ≤ ymax),
                // ni de face (|z| ≤ 0,78 : un peu de profil toujours). Renvoie
                // [x, y, z, lacet] (lacet = variation de cap autour de la verticale).
                H4: f32(4),
                heading(ox, oy, oz, tx, ty, tz, k, ymax) {
                    let nx = ox + (tx - ox) * k, ny = oy + (ty - oy) * k, nz = oz + (tz - oz) * k;
                    const l = Math.hypot(nx, ny, nz) || 1; nx /= l; ny /= l; nz /= l;
                    if (ny > ymax || ny < -ymax) {
                        let hl = Math.hypot(nx, nz);
                        if (hl < 1e-3) { nx = ox || 1; nz = oz; hl = Math.hypot(nx, nz) || 1; }
                        const kk = Math.sqrt(1 - ymax * ymax) / hl; nx *= kk; nz *= kk; ny = ny > 0 ? ymax : -ymax;
                    }
                    if (nz > .78 || nz < -.78) {
                        nz = nz > 0 ? .78 : -.78;
                        const r = Math.sqrt(Math.max(0, .3916 - ny * ny));
                        nx = (nx || ox) < 0 ? -r : r;
                    }
                    const H = this.H4; H[0] = nx; H[1] = ny; H[2] = nz; H[3] = oz * nx - ox * nz;
                    return H;
                },
                ringRX: 2, ringRZ: 1.3,

                // ── Individus des autres espèces : cible errante dans leur couche
                // d'eau, poste autour de la barre au focus, fuite au doigt.
                wander(g, sp) {
                    const f = Math.tan(this.fov / 2), asp = S.W / S.H;
                    const z = sp.depth[0] + rnd() * (sp.depth[1] - sp.depth[0]), hh = f * (this.CAMZ - z), hw = hh * asp;
                    g.tx = M.eye[0] + (rnd() * 2 - 1) * hw * .7;
                    g.ty = M.eye[1] + M.lens * hh + (rnd() * 1.2 - .85) * hh * .8;
                    g.tz = z; g.tt = 6 + rnd() * 8;
                },
                stepAll(dt) {
                    for (const id in this.sp) {
                        if (!this.n[id] || SP[id].school) continue;
                        if (SP[id].path) this.stepMantas(dt, this.sp[id]); else this.stepAgents(dt, null, id, this.sp[id]);
                    }
                },
                stepAgents(dt, P, id, st) {
                    if (dt <= 0) return;
                    const sp = SP[id], t = this.time, f = Math.tan(this.fov / 2), asp = S.W / S.H, lens = M.lens;
                    const b = this.bar, fk = this.focusK, n = st.ag.length, kh = ez(dt, sp.turn || 2.5), ka = ez(dt, sp.agil || 1.2);
                    for (const g of st.ag) {
                        if ((g.tt -= dt) < 0 || Math.hypot(g.tx - g.x, g.ty - g.y, g.tz - g.z) < .5) this.wander(g, sp);
                        let tx = g.tx, ty = g.ty, tz = g.tz;
                        if (fk > .01) {                             // poste autour de la barre, en demi-anneau dessous
                            const a = Math.PI * (.15 + .7 * (g.i + .5) / n) + Math.sin(this.orbitA * .5 + g.i) * .25;
                            const R = this.ringRX * (sp.ring || 1.5);
                            const sx = b[0] + Math.cos(a) * R, sy = b[1] - (sp.below || .9) * (.6 + .4 * Math.sin(a)) - (g.i % 2) * .3;
                            const sz = b[2] - (sp.back || 1) + Math.sin(a * 2 + this.orbitA * .3) * .6;
                            tx += (sx - tx) * fk; ty += (sy - ty) * fk; tz += (sz - tz) * fk;
                        }
                        const dx = tx - g.x, dy = ty - g.y, dz = tz - g.z, d = Math.hypot(dx, dy, dz) + 1e-4;
                        const spd = sp.speed * (sp.cruise ? 1 : Math.min(1, d / .8)) * (1 + g.ex * .8);
                        g.vx += (dx / d * spd - g.vx) * ka; g.vy += (dy / d * spd - g.vy) * ka; g.vz += (dz / d * spd - g.vz) * ka;
                        if (sp.bob) g.vy += Math.sin(t * 1.3 + g.i * 2) * sp.bob * dt;
                        for (const o of st.ag) {                    // chacun son espace
                            if (o === g) continue;
                            const ox = g.x - o.x, oy = g.y - o.y, oz = g.z - o.z, r = (g.sc + o.sc) * .6, d2 = ox * ox + oy * oy + oz * oz;
                            if (d2 < r * r) { const k = (r - Math.sqrt(d2)) / r * 3 * dt; g.vx += ox * k; g.vy += oy * k; g.vz += oz * k; }
                        }
                        if (P && P.down) {                          // doigt : fuite
                            this.toWorld(P.x, P.y, g.z, W3);
                            const fx = g.x - W3[0], fy = g.y - W3[1], fd = Math.hypot(fx, fy) + 1e-3;
                            if (fd < 2.4) { const w = 1 - fd / 2.4; g.vx += fx / fd * w * 4 * dt; g.vy += fy / fd * w * 4 * dt; g.ex = Math.min(1.2, g.ex + w * dt); }
                        }
                        const hh = f * (this.CAMZ - g.z), hw = hh * asp, lx = g.x - M.eye[0], ly = g.y - M.eye[1] - lens * hh;
                        if (lx > hw * .85) g.vx -= (lx - hw * .85) * 2 * dt; else if (lx < -hw * .85) g.vx -= (lx + hw * .85) * 2 * dt;
                        if (ly > hh * .85) g.vy -= (ly - hh * .85) * 2 * dt; else if (ly < -hh * .85) g.vy -= (ly + hh * .85) * 2 * dt;
                        g.x += g.vx * dt; g.y += g.vy * dt; g.z += g.vz * dt;
                        const ps = this.pose;
                        if (ps && ps.id === id && g.i === 0) { g.x = ps.x; g.y = ps.y; g.z = ps.z; g.vx = ps.dx * .05; g.vy = 0; g.vz = ps.dz * .05; }
                        // Cap : la vitesse, ou la barre pendant le regard ; immobile, il garde le sien.
                        const s = Math.hypot(g.vx, g.vy, g.vz) + 1e-5;
                        let cx = g.vx / s, cy = g.vy / s, cz = g.vz / s;
                        if (g.lk > 0) { const bx = b[0] - g.x, bz = b[2] - g.z, bl = Math.hypot(bx, bz) + 1e-4; cx = bx / bl; cy = 0; cz = bz / bl; }
                        else if (s < .03) { cx = g.hx; cy = g.hy; cz = g.hz; }
                        const H = this.heading(g.hx, g.hy, g.hz, cx, cy, cz, g.lk > 0 ? ez(dt, 4) : kh, sp.ymax);
                        g.hx = H[0]; g.hy = H[1]; g.hz = H[2];
                        g.bend += (clamp(-H[3] / dt * .5, -1.5, 1.5) - g.bend) * ez(dt, 4);
                        const sn = clamp(s / (sp.speed * 1.5), 0, 1);
                        g.ph = (g.ph + dt * sp.freq * (.6 + sn + g.ex)) % (TAU * 2);
                        g.ex *= Math.exp(-dt * 1.3); g.fl *= Math.exp(-dt * 1.6); g.lk -= dt;
                        const o = g.i * 4;
                        st.uF[o] = g.x; st.uF[o + 1] = g.y; st.uF[o + 2] = g.z; st.uF[o + 3] = g.sc;
                        st.uD[o] = g.hx; st.uD[o + 1] = g.hy; st.uD[o + 2] = g.hz; st.uD[o + 3] = g.ph;
                        st.uE[o] = g.ex; st.uE[o + 1] = g.bend; st.uE[o + 2] = g.vari; st.uE[o + 3] = sn;
                        st.uX[o] = g.fl; st.uX[o + 1] = g.lk > 0 ? 1 : 0;
                    }
                },
                // Raies : grandes boucles lentes au fond, demi-tours hors champ :
                // à l'écran, une raie traverse en largeur, vue de dessous.
                stepMantas(dt, st) {
                    const t = this.time, f = Math.tan(this.fov / 2), asp = S.W / S.H;
                    for (const g of st.ag) {
                        const m = g.i, dir = m % 2 ? -1 : 1, w = [.045, .036, .05][m], th = t * w * dir + m * 2.4;
                        const cz = [-5.8, -7.4, -4.6][m], dist = this.CAMZ - cz, hw = f * dist * asp;
                        const R = hw * 1.1 + 1.5, rz = [1.3, 1, 1.1][m];
                        const cy = [-.9, .9, -.1][m] + Math.sin(t * .05 + m) * .4 + this.focusK * .5;
                        let x = Math.cos(th) * R, y = cy + Math.sin(th * 2) * .45, z = cz + Math.sin(th) * rz;
                        let dx = -Math.sin(th) * R * dir, dy = Math.cos(th * 2) * .9 * dir, dz = Math.cos(th) * rz * dir;
                        if (this.pin && m === 0) { x = this.pin[0]; y = this.pin[1]; z = this.pin[2]; dx = 1; dy = 0; dz = .15; }
                        const l = Math.hypot(dx, dy, dz) || 1; dx /= l; dy /= l; dz /= l;
                        g.ph = (g.ph + dt * (1.05 + m * .15)) % (TAU * 2);
                        g.ex *= Math.exp(-dt * 1.2);
                        const o = m * 4, sg = dx < 0 ? -1 : 1;
                        st.uF[o] = x; st.uF[o + 1] = y; st.uF[o + 2] = z; st.uF[o + 3] = [1.6, 1.8, 1.4][m];
                        st.uD[o] = dx; st.uD[o + 1] = dy; st.uD[o + 2] = dz; st.uD[o + 3] = g.ph;
                        st.uE[o] = g.ex; st.uE[o + 1] = 0; st.uE[o + 2] = g.vari; st.uE[o + 3] = 0;
                        st.uX[o + 1] = (this.pin && m === 0 ? this.pinRoll || 1.4 : 1.25) * sg + Math.sin(t * .2 + m) * .12;
                    }
                },

                // Impulsions de frappe : le front qui atteint un individu l'illumine.
                pulseHit(x, y, z, a0, a1, o) {
                    const dx = x - this.uPul[o], dy = y - this.uPul[o + 1], dz = z - this.uPul[o + 2];
                    const d = Math.hypot(dx, dy, dz);
                    return d > a0 * PULSE_V && d <= a1 * PULSE_V ? Math.exp(-d / 2.2) : 0;
                },

                update() {
                    const dt = S.dt, P = S.P;
                    this.time += dt;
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

                    // Impulsions de frappe sur le banc.
                    for (let k = 0; k < 4; k++) {
                        const o = k * 4, a0 = this.uPul[o + 3];
                        if (a0 > 6) continue;
                        const a1 = a0 + dt;
                        this.uPul[o + 3] = a1;
                        for (let i = 0; i < this.ns; i++) {
                            const w = this.pulseHit(px[i], py[i], pz[i], a0, a1, o);
                            if (!w) continue;
                            ex[i] = Math.min(1.4, ex[i] + w * 1.1);
                            // Les plus proches se tournent un instant vers la barre.
                            const dx = px[i] - this.uPul[o], dy = py[i] - this.uPul[o + 1], dz = pz[i] - this.uPul[o + 2];
                            const k2 = w * .7 / (Math.hypot(dx, dy, dz) + 1e-3);
                            vx[i] -= dx * k2 + (rnd() - .5) * w * .4; vy[i] -= dy * k2 + (rnd() - .5) * w * .4; vz[i] -= dz * k2;
                        }
                        for (const id in this.sp) {
                            if (!this.n[id] || SP[id].school) continue;
                            const sp = SP[id], st = this.sp[id];
                            for (const g of st.ag) {
                                const j = g.i * 4, w = this.pulseHit(st.uF[j], st.uF[j + 1], st.uF[j + 2], a0, a1, o);
                                if (!w) continue;
                                g.ex = Math.min(1.2, g.ex + w * 1.5); g.fl = Math.max(g.fl, Math.min(1, .6 + w));
                                if (sp.look) g.lk = sp.look;               // l'hippocampe se retourne vers la barre
                                if (sp.dart) {                             // le clown, le requin filent vers elle
                                    const dx = this.bar[0] - st.uF[j], dy = this.bar[1] - st.uF[j + 1], dz = this.bar[2] - st.uF[j + 2], d = Math.hypot(dx, dy, dz) + 1e-3;
                                    g.vx += dx / d * sp.dart; g.vy += dy / d * sp.dart; g.vz += dz / d * sp.dart;
                                }
                            }
                        }
                    }

                    // Toucher : onde de lumière à l'appui + petite dispersion.
                    if (P && P.down && !this.wasDown) {
                        this.toWorld(P.x, P.y, -1, this.rip); this.rip[3] = 0;
                        for (let i = 0; i < this.ns; i++) {
                            const dx = px[i] - this.rip[0], dy = py[i] - this.rip[1], d = Math.hypot(dx, dy) + .05;
                            if (d < 2.2) { const k = (2.2 - d) / 2.2 * 2.2 / d; vx[i] += dx * k; vy[i] += dy * k; }
                        }
                    }
                    this.wasDown = !!(P && P.down);
                    this.rip[3] += dt;

                    this.step(dt, P);
                    for (const id in this.sp) {
                        if (!this.n[id] || SP[id].school) continue;
                        if (SP[id].path) this.stepMantas(dt, this.sp[id]); else this.stepAgents(dt, P, id, this.sp[id]);
                    }

                    // Halo du fond : glisse vers la barre quand elle a le focus.
                    const g = this.bg.glow, k = this.focusK;
                    const bnx = this.barOk ? this.bx / S.W * 2 - 1 : 0, bny = this.barOk ? 1 - this.by / S.H * 2 : .6;
                    g[0] = .15 + (bnx - .15) * k; g[1] = 1.05 + (bny - 1.05) * k; g[2] = .9 - .25 * k; g[3] = (.2 + .1 * k) * (this.deep ? .55 : 1) + this.suck * .22;
                    this.bg.fx[0] = this.deep ? 0 : .15;          // abysses : plus de rayons de surface
                },
                // Uniformes communs d'une espèce.
                use(id) {
                    const st = this.sp[id], u = S.common(st.prog, this.fog);
                    gl.uniform4fv(u.uRip, this.rip); gl.uniform4fv(u.uPul, this.uPul);
                    gl.uniform4fv(u.uBar, this.bar); gl.uniform1f(u.uSuck, SP[id].suck === false ? 0 : this.suck);
                    return u;
                },
                draw() {
                    S.ink = 1;
                    S.blendPoints();
                    const u = S.common(this.sprog, this.fog);
                    gl.uniform4fv(u.uRip, this.rip); gl.uniform4fv(u.uPul, this.uPul);
                    K.draw(this.sprog, this.snow, 0, S.count(this.snow.n));
                    for (const id in SP) {
                        const n = this.n[id], sp = SP[id];
                        if (!n || sp.school) continue;
                        const st = this.sp[id], v = this.use(id);
                        gl.uniform4fv(v.uF, st.uF); gl.uniform4fv(v.uD, st.uD); gl.uniform4fv(v.uE, st.uE); gl.uniform4fv(v.uX, st.uX);
                        K.draw(st.prog, st.mesh, 0, n * sp.per);
                    }
                    if (this.ns) {
                        const st = this.sp.sardine, v = this.use('sardine');
                        const cnt = Math.max(B * 24, S.count(st.mesh.n));
                        for (let b = 0; b < this.ns / B; b++) {
                            gl.uniform4fv(v.uF, this.vF[b]); gl.uniform4fv(v.uD, this.vD[b]); gl.uniform4fv(v.uE, this.vE[b]); gl.uniform4fv(v.uX, this.vX[b]);
                            K.draw(st.prog, st.mesh, 0, cnt);
                        }
                    }
                },
            };
        },
    });
})();
