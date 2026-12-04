package io.nyx.browser

import java.util.Locale

/**
 * Document HTML de la page de lecture : article déjà nettoyé par Rust
 * ([NyxReader]), habillé aux couleurs de la palette Nyx (ou WuOS quand Nyx
 * la suit). Aucun script : la WebView de lecture a JavaScript coupé et la
 * CSP n'autorise que les images https / data: et les styles en ligne.
 *
 * Seules des valeurs sûres sont insérées : HTML de l'article, titre, site
 * et auteur échappés par Rust ; langue et sens validés par Rust ; couleurs
 * et nombres formatés ici.
 */
object ReaderPage {
    /** CSP de la page (cf. docs/reader.md). */
    const val CSP = "default-src 'none'; img-src https: data:; style-src 'unsafe-inline'"

    private const val SERIF = "'Noto Serif', 'Source Serif Pro', Georgia, serif"
    private const val SANS = "system-ui, Roboto, 'Noto Sans', sans-serif"

    fun render(article: ReaderActivity.Article, p: NyxPalette, serif: Boolean, minutesLabel: String): String {
        val lang = if (article.lang.isNotEmpty()) " lang=\"${article.lang}\"" else ""
        val dir = if (article.dir.isNotEmpty()) " dir=\"${article.dir}\"" else ""
        val meta = listOf(article.site, article.byline, escape(minutesLabel))
            .filter { it.isNotEmpty() }
            .joinToString("<span class=\"dot\">·</span>")
        return buildString {
            append("<!DOCTYPE html><html").append(lang).append(dir).append("><head><meta charset=\"utf-8\">")
            append("<meta http-equiv=\"Content-Security-Policy\" content=\"").append(CSP).append("\">")
            append("<meta name=\"referrer\" content=\"no-referrer\">")
            append("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">")
            append("<title>").append(article.title).append("</title>")
            append("<style>").append(css(p, serif)).append("</style></head><body><main>")
            append("<header><p class=\"meta\">").append(meta).append("</p>")
            append("<h1 class=\"title\">").append(article.title).append("</h1></header>")
            append("<article>").append(article.html).append("</article>")
            append("</main></body></html>")
        }
    }

    /** `#rrggbb` (alpha ignoré : la page est opaque). */
    private fun hex(color: Int): String = String.format(Locale.ROOT, "#%06X", color and 0xFFFFFF)

    private fun escape(s: String): String = s
        .replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")

    private fun css(p: NyxPalette, serif: Boolean): String {
        val bg = hex(p.bg)
        val text = hex(p.text)
        val text2 = hex(p.text2)
        val muted = hex(p.muted)
        val accent = hex(p.accent)
        val surface = hex(p.surface)
        val line = hex(p.line)
        val body = if (serif) SERIF else SANS
        val scheme = if (p.light) "light" else "dark"
        return """
            :root{color-scheme:$scheme}
            html{-webkit-text-size-adjust:100%}
            body{margin:0;background:$bg;color:$text;font-family:$body;font-size:19px;line-height:1.7;overflow-wrap:break-word;-webkit-tap-highlight-color:transparent}
            main{max-width:38em;margin:0 auto;padding:12px 22px 72px}
            header{margin-bottom:1.4em;padding-bottom:1em;border-bottom:1px solid $line}
            .meta{margin:0 0 .6em;font-family:$SANS;font-size:.72em;line-height:1.5;letter-spacing:.02em;color:$muted}
            .dot{margin:0 .5em}
            .title{margin:0;font-size:1.65em;line-height:1.22;font-weight:700;color:$text}
            h1,h2,h3,h4,h5,h6{line-height:1.3;margin:1.6em 0 .5em;color:$text}
            h1{font-size:1.45em}h2{font-size:1.3em}h3{font-size:1.15em}h4,h5,h6{font-size:1em}
            p,ul,ol,dl,blockquote,pre,figure,table{margin:0 0 1.1em}
            ul,ol{padding-left:1.4em}li{margin:.25em 0}
            a{color:$accent;text-decoration:underline;text-decoration-thickness:1px;text-underline-offset:2px}
            img{display:block;max-width:100%;height:auto;margin:1.2em auto;border-radius:8px;background:$surface}
            figure{margin-left:0;margin-right:0}
            figcaption{margin-top:-.6em;font-family:$SANS;font-size:.75em;line-height:1.45;color:$muted;text-align:center}
            blockquote{margin-left:0;padding:.1em 0 .1em 1em;border-left:3px solid $accent;color:$text2}
            hr{border:0;border-top:1px solid $line;margin:2em 0}
            code,kbd,samp{font-family:monospace;font-size:.86em;background:$surface;border-radius:4px;padding:.1em .3em}
            pre{background:$surface;border:1px solid $line;border-radius:8px;padding:12px 14px;overflow-x:auto;line-height:1.45}
            pre code{background:none;padding:0;font-size:.82em}
            table{display:block;max-width:100%;overflow-x:auto;border-collapse:collapse;font-size:.88em}
            th,td{border:1px solid $line;padding:6px 9px;text-align:left;vertical-align:top}
            th{background:$surface}
            mark{background:$accent;color:$bg}
            small,sub,sup{font-size:.75em}
        """.trimIndent()
    }
}
