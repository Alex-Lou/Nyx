/* Nyx — animation d'ouverture (« splash ») : trois scènes 3D en WebGL,
 * nées du logo (croissant, vague, étoile).
 *
 * · Éclipse : une lune 3D d'abord dans l'ombre ; la lumière glisse et
 *   sculpte le croissant, la vague d'aurore se trace, l'étoile s'allume.
 * · Constellation (défaut) : des milliers de points tourbillonnent en
 *   profondeur puis se posent sur la forme exacte du logo.
 * · Marée : des rubans d'aurore filent en perspective et se resserrent en
 *   la vague du logo, pendant que la lune se lève dans la brume.
 *
 * Chaque scène dure DURATION ms, puis le mot « Nyx » et « une lumière plus
 * douce » restent sur l'image finale : la boucle d'images S'ARRÊTE (plus
 * aucun calcul par image). `finish()` fond le tout en FADE ms puis rend
 * le contexte WebGL et retire les éléments ; `destroy()` le fait sans
 * attendre.
 *
 * Couleurs : jetons --nyx-* de la page (palette Nyx, ou WuOS quand on la
 * suit), lus une fois au démarrage. Animations réduites : une seule image,
 * l'image finale. Sans WebGL : fond de nuit et mot « Nyx » seuls.
 *
 * Utilisé par : le chrome Windows (calque plein écran au démarrage), la
 * page des Paramètres Windows (aperçu, script recopié en ligne), Android
 * (`splash.html`, calque après l'icône du système et aperçu). Script
 * classique, sans module ES ; aucune ressource réseau.
 */
(function () {
    'use strict';
    if (window.NyxSplash) return;

    const DURATION = 1800;
    const FADE = 300;
    /** Part de l'animation après laquelle le mot « Nyx » apparaît. */
    const MARK_AT = 0.62;
    const CHOICES = ['eclipse', 'constellation', 'maree'];

    // ── Couleurs (jetons --nyx-*) ────────────────────────────────────────
    const FALLBACK = { neb: '#9d6ef7', moon: '#c8d6ff', aur: '#4af2c8', bg: '#05070b' };

    function rgb(str, fallback) {
        const g = document.createElement('canvas').getContext('2d');
        g.fillStyle = fallback;
        if (str) g.fillStyle = str;
        const m = /^#([0-9a-f]{6})$/i.exec(g.fillStyle);
        const n = m ? parseInt(m[1], 16) : 0;
        return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
    }

    /** Palette lue une fois : nébuleuse, lune, aurore, fond de nuit. */
    function palette() {
        const cs = getComputedStyle(document.documentElement);
        const tok = (n) => cs.getPropertyValue(n).trim();
        const pal = {
            neb: rgb(tok('--nyx-nebula'), FALLBACK.neb),
            moon: rgb(tok('--nyx-star'), FALLBACK.moon),
            aur: rgb(tok('--nyx-aurora'), FALLBACK.aur),
            bg: rgb(tok('--nyx-bg2') || tok('--nyx-void'), FALLBACK.bg),
        };
        // Thème clair (WuOS) : la scène garde une nuit, teintée par le fond.
        if (tok('--nyx-light') === '1') pal.bg = pal.bg.map((c) => c * 0.12);
        return pal;
    }

    const css = (c) => `rgb(${c.map((v) => Math.round(v * 255)).join(',')})`;

    // ── WebGL ────────────────────────────────────────────────────────────
    function compile(gl, vs, fs) {
        const shader = (type, src) => {
            const s = gl.createShader(type);
            gl.shaderSource(s, src);
            gl.compileShader(s);
            if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) || 'shader');
            return s;
        };
        const v = shader(gl.VERTEX_SHADER, vs);
        const f = shader(gl.FRAGMENT_SHADER, fs);
        const p = gl.createProgram();
        gl.attachShader(p, v);
        gl.attachShader(p, f);
        gl.linkProgram(p);
        gl.deleteShader(v);
        gl.deleteShader(f);
        if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) || 'programme');
        return p;
    }

    const PRECISION = '#ifdef GL_FRAGMENT_PRECISION_HIGH\nprecision highp float;\n#else\nprecision mediump float;\n#endif\n';

    // ── Éclipse et Marée : un seul fragment shader plein écran ───────────
    const QUAD_VS = 'attribute vec2 a;void main(){gl_Position=vec4(a,0.,1.);}';
    const SCENE_FS = PRECISION + `
uniform vec2 R; uniform float T, P; uniform int M;
uniform vec3 NEB, MOON, AUR, BG;
float h21(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
  return mix(mix(h21(i),h21(i+vec2(1,0)),f.x),mix(h21(i+vec2(0,1)),h21(i+1.),f.x),f.y);}
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<5;i++){s+=a*vn(p);p*=2.03;a*=.5;}return s;}
float stars(vec2 u){vec2 g=floor(u*90.);float h=h21(g);vec2 f=fract(u*90.)-.5;
  return step(.985,h)*smoothstep(.12,0.,length(f))*(.5+.5*sin(T*2.+h*40.));}
/* Lune (sphère) éclairée par L, k = intensité du bord ; couleur + couverture. */
vec4 moon(vec2 p, vec2 c, float r, vec3 L, float k){
  vec2 d=p-c; float q=dot(d,d); float dist=sqrt(q); vec3 col=vec3(0.); float a=0.;
  if(q<r*r){
    vec3 n=vec3(d/r, sqrt(1.-q/(r*r)));
    float rough=fbm(n.xy*4.+3.)*.55+fbm(n.xy*11.)*.25;
    float lam=max(dot(n,L),0.);
    vec3 lit=mix(NEB*.9, MOON, pow(lam,1.4))*(.78+.35*rough);
    vec3 shadow=BG*1.4+NEB*.05*rough;
    col=mix(shadow,lit,smoothstep(0.,.35,lam));
    float rim=pow(1.-n.z,3.)*(.35+.65*max(dot(normalize(vec3(n.xy,0.)+.001),normalize(vec3(L.xy,0.)+.001)),0.));
    col+=AUR*rim*.35*k+MOON*rim*.15*k;
    a=1.;
  }
  float side=max(dot(normalize(d+1e-4),normalize(L.xy+1e-4)),0.);
  float glow=exp(-max(dist-r,0.)/(r*.22))*side*k*(1.-a);
  col+=mix(NEB,MOON,.5)*glow*.55;
  return vec4(col,max(a,glow));
}
float wave(vec2 p, float y0, float amp, float fr, float ph, float w){
  float y=y0+amp*sin(p.x*fr+ph);
  return exp(-pow((p.y-y)/w,2.));
}
float sparkle(vec2 p, vec2 c, float s){
  vec2 d=abs(p-c)/s; float x=max(exp(-d.x*14.)*exp(-d.y*2.2),exp(-d.y*14.)*exp(-d.x*2.2));
  return x+exp(-length(p-c)/s*5.)*.6;
}
void main(){
  vec2 uv=gl_FragCoord.xy/R; vec2 p=(gl_FragCoord.xy-.5*R)/R.y;
  vec3 col=mix(BG, BG+NEB*.09, smoothstep(-.6,.5,p.y));
  col+=stars(uv*vec2(R.x/R.y,1.))*.6;
  float t=P;
  if(M==0){
    /* Éclipse : la lumière vient de derrière puis glisse à gauche. */
    float e=smoothstep(0.,.75,t);
    vec3 L=normalize(mix(vec3(.15,.1,-1.),vec3(-.92,-.22,-.22),e));
    vec4 m=moon(p,vec2(0.,.10+.01*(1.-e)),.11,L,e);
    col=mix(col,m.rgb,clamp(m.a,0.,1.));
    float x0=-.10+.21*smoothstep(.35,1.,t);
    for(int i=0;i<3;i++){
      float fi=float(i);
      float w=wave(p,-.02-.0025*fi,.011,70.,-T*1.5+fi*.8,.0032+.0018*fi);
      float mask=smoothstep(x0+.012,x0-.02,p.x)*step(-.095,p.x)*step(p.x,.095);
      col+=AUR*w*mask*(1.15-.4*fi);
    }
    col+=MOON*sparkle(p,vec2(.10,.19),.026)*smoothstep(.7,1.,t)*(.8+.2*sin(T*6.));
  } else {
    /* Marée : rubans en perspective qui convergent, lune qui se lève. */
    float e=1.-pow(1.-t,3.);
    float rise=smoothstep(.15,.9,t);
    vec3 L=normalize(vec3(-.92,-.22,-.22));
    float fog=fbm(vec2(p.x*2.5+T*.05,p.y*3.-T*.03));
    col+=NEB*.12*fog*smoothstep(.3,-.4,p.y);
    vec4 m=moon(p,vec2(0.,mix(-.10,.10,rise)),.11,L,rise);
    col=mix(col,m.rgb,clamp(m.a,0.,1.)*smoothstep(-.01,.03,p.y+.02));
    for(int i=0;i<6;i++){
      float fi=float(i);
      float z=1.+fi*.55;
      float y=-.05-(.25+mix(.55,0.,e))/z+.012*fi*(1.-e);
      float w=wave(p,mix(y,-.02,e),mix(.03+.02/z,.011,e),mix(30./z,70.,e),-T*2.2+fi,mix(.004+.01/z,.0032,e));
      float half_=mix(.6,.095,e);
      float mask=smoothstep(half_+.012,half_-.012,abs(p.x));
      col+=AUR*w*mask*(1.1-fi*.12)*smoothstep(0.,.25,t)*mix(1.,1.-fi*.13,e);
    }
    col+=MOON*sparkle(p,vec2(.10,.19),.026)*smoothstep(.75,1.,t);
  }
  col=1.-exp(-col*1.25);
  gl_FragColor=vec4(col,1.);
}`;

    function shaderScene(gl, mode, pal) {
        const prog = compile(gl, QUAD_VS, SCENE_FS);
        const buf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, buf);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
        gl.useProgram(prog);
        const loc = gl.getAttribLocation(prog, 'a');
        gl.enableVertexAttribArray(loc);
        gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
        const u = (n) => gl.getUniformLocation(prog, n);
        const uR = u('R'), uT = u('T'), uP = u('P');
        gl.uniform1i(u('M'), mode);
        gl.uniform3fv(u('NEB'), pal.neb);
        gl.uniform3fv(u('MOON'), pal.moon);
        gl.uniform3fv(u('AUR'), pal.aur);
        gl.uniform3fv(u('BG'), pal.bg);
        return {
            draw(w, h, time, p) {
                gl.viewport(0, 0, w, h);
                gl.uniform2f(uR, w, h);
                gl.uniform1f(uT, time);
                gl.uniform1f(uP, p);
                gl.drawArrays(gl.TRIANGLES, 0, 3);
            },
            dispose() {
                gl.deleteBuffer(buf);
                gl.deleteProgram(prog);
            },
        };
    }

    // ── Constellation : nuage de points qui se pose sur le logo ──────────

    /** Cibles des points : (x, y, région, aléa), tirées dans le logo. */
    function logoTargets(n) {
        const S = 220;
        const c = document.createElement('canvas');
        c.width = c.height = S;
        const g = c.getContext('2d', { willReadFrequently: true });
        g.scale(S / 108, S / 108);
        const moonP = new Path2D('M52.62,26.04 A24,24 0 1,0 75.12,61.4 A21,21 0 0,1 52.62,26.04 Z');
        const waveP = new Path2D('M34,80 Q39,75 44,80 T54,80 T64,80 T74,80');
        const starP = new Path2D('M76,29 L77.2,32.8 L81,34 L77.2,35.2 L76,39 L74.8,35.2 L71,34 L74.8,32.8 Z');
        const layer = (draw) => {
            g.clearRect(0, 0, 108, 108);
            draw();
            const d = g.getImageData(0, 0, S, S).data;
            const out = [];
            for (let i = 0; i < S * S; i++) if (d[i * 4 + 3] > 128) out.push(i);
            return out;
        };
        const pm = layer(() => { g.fillStyle = '#fff'; g.fill(moonP); });
        const pw = layer(() => { g.strokeStyle = '#fff'; g.lineWidth = 3.4; g.lineCap = 'round'; g.stroke(waveP); });
        const ps = layer(() => { g.fillStyle = '#fff'; g.fill(starP); g.beginPath(); g.arc(76, 34, 2.2, 0, 6.3); g.fill(); });
        const out = new Float32Array(n * 4);
        for (let i = 0; i < n; i++) {
            const r = Math.random();
            const [arr, reg] = r < 0.62 ? [pm, 0] : r < 0.93 ? [pw, 1] : [ps, 2];
            const idx = arr[(Math.random() * arr.length) | 0];
            out[i * 4] = ((idx % S) / S - 0.5) * 2;
            out[i * 4 + 1] = -(((idx / S) | 0) / S - 0.5) * 2 + 0.1;
            out[i * 4 + 2] = reg;
            out[i * 4 + 3] = Math.random();
        }
        return out;
    }

    const POINTS_VS = `attribute vec4 aT; attribute vec3 aS;
uniform float P, T, A; uniform vec3 NEB, MOON, AUR;
varying vec3 vC; varying float vA;
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
void main(){
  float d=aT.w*.35;
  float k=clamp((P-d)/(1.-.35),0.,1.); float e=1.-pow(1.-k,3.);
  vec3 tgt=vec3(aT.xy*.3,0.);
  vec3 s=aS; s.xz=rot(T*.25+(1.-e)*2.5)*s.xz;
  vec3 p=mix(s,tgt,e);
  p.z+=sin(T*1.7+aT.w*30.)*.015*e;
  float z=mix(3.6,2.4,e)-p.z;
  gl_Position=vec4(p.x/z*2.2/A, p.y/z*2.2, 0., 1.);
  gl_PointSize=(1.1+1.5*e)*(3./z)*(aT.z>1.5?1.5:1.)*U_SCALE;
  vC=aT.z<.5?mix(NEB,MOON,aT.w*.7):aT.z<1.5?AUR:MOON;
  vA=mix(.3,.5,e);
}`;
    const POINTS_FS = `precision mediump float; varying vec3 vC; varying float vA;
void main(){vec2 d=gl_PointCoord-.5;float r=dot(d,d);if(r>.25)discard;
  float a=(exp(-r*30.)+exp(-r*8.)*.35)*vA;gl_FragColor=vec4(vC*(1.+exp(-r*40.)*.6),a);}`;

    function pointsScene(gl, _mode, pal, opts) {
        // Taille des points proportionnelle à la hauteur (calque ou aperçu).
        const scale = Math.max(0.6, Math.min(2.5, opts.height / 560));
        const prog = compile(gl, POINTS_VS.replace('U_SCALE', scale.toFixed(3)), POINTS_FS);
        gl.useProgram(prog);
        const n = opts.small ? 3000 : 6000;
        const sphere = new Float32Array(n * 3);
        for (let k = 0; k < n; k++) {
            const a = Math.random() * 6.283, b = Math.acos(2 * Math.random() - 1), r = 1.2 + Math.random() * 1.4;
            sphere[k * 3] = r * Math.sin(b) * Math.cos(a);
            sphere[k * 3 + 1] = r * Math.cos(b) * 0.8;
            sphere[k * 3 + 2] = r * Math.sin(b) * Math.sin(a);
        }
        const bufs = [];
        const attrib = (data, name, size) => {
            const b = gl.createBuffer();
            bufs.push(b);
            gl.bindBuffer(gl.ARRAY_BUFFER, b);
            gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
            const l = gl.getAttribLocation(prog, name);
            gl.enableVertexAttribArray(l);
            gl.vertexAttribPointer(l, size, gl.FLOAT, false, 0, 0);
        };
        attrib(logoTargets(n), 'aT', 4);
        attrib(sphere, 'aS', 3);
        const u = (name) => gl.getUniformLocation(prog, name);
        const uP = u('P'), uT = u('T'), uA = u('A');
        gl.uniform3fv(u('NEB'), pal.neb);
        gl.uniform3fv(u('MOON'), pal.moon);
        gl.uniform3fv(u('AUR'), pal.aur);
        gl.enable(gl.BLEND);
        gl.blendFunc(gl.SRC_ALPHA, gl.ONE);
        return {
            draw(w, h, time, p) {
                gl.viewport(0, 0, w, h);
                gl.clearColor(pal.bg[0], pal.bg[1], pal.bg[2], 1);
                gl.clear(gl.COLOR_BUFFER_BIT);
                gl.uniform1f(uP, p);
                gl.uniform1f(uT, time);
                gl.uniform1f(uA, w / h);
                gl.drawArrays(gl.POINTS, 0, n);
            },
            dispose() {
                bufs.forEach((b) => gl.deleteBuffer(b));
                gl.deleteProgram(prog);
            },
        };
    }

    /** Scène par choix (identifiants de nyx_core::splash::Choice). */
    const SCENES = {
        eclipse: (gl, pal, o) => shaderScene(gl, 0, pal, o),
        constellation: (gl, pal, o) => pointsScene(gl, 1, pal, o),
        maree: (gl, pal, o) => shaderScene(gl, 1, pal, o),
    };

    // ── Calque : canevas + mot « Nyx » ───────────────────────────────────
    const STYLE = `.nyx-splash{position:relative;overflow:hidden;background:var(--ns-bg)}
.nyx-splash>canvas{position:absolute;inset:0;width:100%;height:100%;display:block}
.nyx-splash>.ns-mark{position:absolute;left:0;right:0;bottom:22%;text-align:center;pointer-events:none;
 opacity:0;transform:translateY(8px);transition:opacity .7s ease,transform .9s cubic-bezier(.22,1,.36,1);
 font-family:Inter,"Segoe UI Variable Display","Segoe UI",system-ui,sans-serif}
.nyx-splash>.ns-mark.on{opacity:1;transform:none}
.nyx-splash>.ns-mark b{display:block;font-weight:200;letter-spacing:.16em;padding-left:.16em;
 background:linear-gradient(135deg,#fff,var(--ns-moon) 45%,var(--ns-neb));-webkit-background-clip:text;background-clip:text;color:transparent}
.nyx-splash>.ns-mark span{display:block;margin-top:.5em;letter-spacing:.2em;text-transform:uppercase;color:var(--ns-moon);opacity:.75}
@media (prefers-reduced-motion: reduce){.nyx-splash>.ns-mark{transition:none}}`;

    function injectStyle() {
        if (document.getElementById('nyx-splash-css')) return;
        const s = document.createElement('style');
        s.id = 'nyx-splash-css';
        s.textContent = STYLE;
        (document.head || document.documentElement).appendChild(s);
    }

    /**
     * Joue `opts.choice` dans `host` (élément déjà dimensionné).
     * opts : choice, reduce (image finale seule), small (aperçu : moins de
     * points), mark (false : sans le mot « Nyx »), onEnd (après finish /
     * destroy), onShown (animation terminée, image finale posée).
     * Rend { finish(), destroy(), replay(), ok } ; ok = false sans WebGL.
     */
    function play(host, opts) {
        opts = opts || {};
        const choice = CHOICES.includes(opts.choice) ? opts.choice : 'constellation';
        const reduce = Boolean(opts.reduce) || matchMedia('(prefers-reduced-motion: reduce)').matches;
        injectStyle();
        const pal = palette();
        host.classList.add('nyx-splash');
        host.style.setProperty('--ns-bg', css(pal.bg));
        host.style.setProperty('--ns-moon', css(pal.moon));
        host.style.setProperty('--ns-neb', css(pal.neb));

        const w = Math.max(1, host.clientWidth), h = Math.max(1, host.clientHeight);
        const dpr = Math.min(window.devicePixelRatio || 1, opts.small ? 2 : 1.5);
        const canvas = document.createElement('canvas');
        canvas.width = Math.round(w * dpr);
        canvas.height = Math.round(h * dpr);
        canvas.setAttribute('aria-hidden', 'true');
        const mark = document.createElement('div');
        mark.className = 'ns-mark';
        mark.setAttribute('aria-hidden', 'true');
        const size = Math.min(w, h);
        mark.innerHTML = '<b></b><span></span>';
        mark.firstChild.textContent = 'Nyx';
        mark.firstChild.style.fontSize = Math.round(Math.max(18, size * 0.15)) + 'px';
        mark.lastChild.textContent = 'une lumière plus douce';
        mark.lastChild.style.fontSize = Math.max(7, size * 0.034).toFixed(1) + 'px';
        host.append(canvas);
        if (opts.mark !== false) host.append(mark);

        let gl = null, scene = null, raf = 0, start = 0, ended = false, fadeTimer = 0;
        try {
            gl = canvas.getContext('webgl', { antialias: true, alpha: false, premultipliedAlpha: false, powerPreference: 'low-power' });
            if (gl) scene = SCENES[choice](gl, pal, { small: Boolean(opts.small), height: canvas.height });
        } catch (e) {
            // Pilote sans WebGL ou shader refusé : fond de nuit et mot seuls.
            scene = null;
        }

        const shown = () => {
            mark.classList.add('on');
            if (opts.onShown) opts.onShown();
        };
        const frame = (now) => {
            raf = 0;
            if (!start) start = now;
            const p = Math.min((now - start) / DURATION, 1);
            scene.draw(canvas.width, canvas.height, now / 1000, p);
            if (p >= MARK_AT) mark.classList.add('on');
            if (p < 1) raf = requestAnimationFrame(frame);
            else shown();
        };
        const run = () => {
            if (!scene) { shown(); return; }
            if (reduce) {
                scene.draw(canvas.width, canvas.height, 0, 1);
                shown();
                return;
            }
            start = 0;
            mark.classList.remove('on');
            raf = requestAnimationFrame(frame);
        };

        function destroy() {
            if (ended) return;
            ended = true;
            if (raf) cancelAnimationFrame(raf);
            clearTimeout(fadeTimer);
            try {
                if (scene) scene.dispose();
                const lose = gl && gl.getExtension('WEBGL_lose_context');
                if (lose) lose.loseContext();
            } catch (e) {
                // Contexte déjà perdu : rien à rendre.
            }
            scene = null;
            gl = null;
            canvas.width = canvas.height = 0;
            canvas.remove();
            mark.remove();
            host.classList.remove('nyx-splash');
            host.style.transition = '';
            host.style.opacity = '';
            if (opts.onEnd) opts.onEnd();
        }

        function finish() {
            if (ended || fadeTimer) return;
            if (reduce) { destroy(); return; }
            host.style.transition = `opacity ${FADE}ms ease`;
            host.style.opacity = '0';
            fadeTimer = setTimeout(destroy, FADE);
        }

        function replay() {
            if (ended || !scene || raf) return;
            run();
        }

        run();
        return { finish, destroy, replay, ok: Boolean(scene) };
    }

    window.NyxSplash = { play, CHOICES, DURATION, FADE };

    // ── Page autonome (splash.html, Android) : `?v=…&mode=…` ─────────────
    // mode : full (calque de démarrage), preview (aperçu, rejoué au
    // toucher), still (image finale, vignettes). Rien d'autre n'est lu.
    const auto = document.querySelector('[data-nyx-splash]');
    if (auto) {
        const q = new URLSearchParams(location.search);
        const mode = q.get('mode') || 'full';
        const still = mode === 'still';
        const run = window.NyxSplash.current = play(auto, {
            choice: q.get('v'),
            reduce: still || q.get('reduce') === '1',
            small: mode === 'preview',
            mark: q.get('mark') !== '0',
        });
        if (mode === 'preview') auto.addEventListener('click', () => run.replay());
        // Page quittée ou masquée : contexte WebGL rendu tout de suite.
        addEventListener('pagehide', () => run.destroy());
    }
})();
