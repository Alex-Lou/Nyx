package io.nyx.browser

/**
 * Pont vers le nettoyage du mode lecture (`nyx-ffi/reader_api.rs`, export
 * `Java_io_nyx_browser_NyxReader_prepare`). La bibliothèque native est
 * chargée par [NyxCore] ; sans elle, aucun article n'est jamais affiché
 * (pas de repli Kotlin : le HTML non nettoyé ne doit pas être rendu).
 */
object NyxReader {
    @JvmStatic private external fun prepare(extracted: String, pageUrl: String): String?

    /**
     * JSON de l'extracteur → JSON prêt à afficher (`found`, `title`,
     * `site`, `byline`, `lang`, `dir`, `html`, `minutes`). Long : à
     * appeler hors du thread UI.
     */
    fun safePrepare(extracted: String, pageUrl: String): String {
        if (!NyxCore.loaded) return NOT_FOUND
        return try {
            prepare(extracted, pageUrl) ?: NOT_FOUND
        } catch (e: UnsatisfiedLinkError) {
            // Bibliothèque plus ancienne que l'appli (sans cet export).
            NOT_FOUND
        }
    }

    private const val NOT_FOUND = "{\"found\":false}"
}
