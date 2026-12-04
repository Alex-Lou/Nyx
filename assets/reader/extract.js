/*
 * Nyx — extraction du « Mode lecture » (Android, ReaderMode.kt).
 *
 * Exécuté dans la page par evaluateJavascript, concaténé à Readability.js
 * (Mozilla, Apache-2.0, cf. docs/reader.md) à l'intérieur d'une fonction
 * anonyme : rien n'est ajouté aux globales de la page, et `module` y vaut
 * `undefined` (Readability ne s'exporte nulle part).
 *
 * Travaille sur une COPIE du document : la page affichée n'est jamais
 * modifiée. Une copie n'a pas de contexte de navigation — ni script
 * exécuté, ni image chargée pendant l'analyse.
 *
 * Renvoie { title, byline, siteName, lang, dir, content } ou null. Rien
 * de tout cela n'est fiable (la page peut avoir trafiqué le DOM ou les
 * prototypes) : Kotlin le passe tel quel à Rust (nyx_core::reader), qui
 * reconstruit le HTML à partir d'une liste blanche.
 */
function nyxReaderExtract() {
  /* HTML renvoyé plafonné (le pont evaluateJavascript copie tout). */
  var MAX_CONTENT = 1500000;
  /* Images recopiées depuis la page vivante, au plus. */
  var MAX_IMAGES = 3000;

  function text(v) {
    return typeof v === 'string' ? v : '';
  }

  try {
    var doc = document;
    if (!doc || !doc.documentElement || !doc.body) return null;
    var copy = doc.cloneNode(true);

    /*
     * Images : la source réellement affichée par le navigateur
     * (`currentSrc` : srcset et chargement différé déjà résolus), que la
     * copie ne connaît pas. Les deux listes sont dans le même ordre.
     */
    var live = doc.images;
    var copies = copy.images;
    var n = Math.min(live.length, copies.length, MAX_IMAGES);
    for (var i = 0; i < n; i++) {
      var src = live[i].currentSrc;
      if (typeof src === 'string' && src.indexOf('https:') === 0) copies[i].setAttribute('src', src);
    }

    var article = new Readability(copy, {
      charThreshold: 300,
      keepClasses: false,
      maxElemsToParse: 80000
    }).parse();
    if (!article || !article.content) return null;

    var content = text(article.content);
    if (content.length > MAX_CONTENT) content = content.slice(0, MAX_CONTENT);
    return {
      title: text(article.title),
      byline: text(article.byline),
      siteName: text(article.siteName),
      lang: text(article.lang) || text(doc.documentElement.lang),
      dir: text(article.dir),
      content: content
    };
  } catch (e) {
    /* Page hostile, Trusted Types, document trop gros… : pas d'article. */
    return null;
  }
}
