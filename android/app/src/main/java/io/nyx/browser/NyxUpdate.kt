package io.nyx.browser

/**
 * Pont JNI « mises à jour intégrées » (`crates/nyx-ffi`, modules
 * `update_api` et `jni_exports::update`). Toute décision de confiance vit
 * en Rust (`nyx-update`) : signature Ed25519 du manifeste avec la clé
 * publique compilée, anti-retour arrière, empreinte SHA-256 de l'APK.
 */
object NyxUpdate {
    /** Même bibliothèque que [NyxCore] (chargée par son initialiseur). */
    val loaded: Boolean get() = NyxCore.loaded

    /** Clé publique compilée ? Sinon : aucune vérification, aucun réseau. */
    @JvmStatic external fun enabled(): Boolean

    /**
     * Vérifie `latest.json` + `latest.json.sig`.
     * `{"ok":true,"newer":bool,"manifest":{…}}` ou `{"ok":false,"error":"…"}`.
     */
    @JvmStatic external fun verify(manifest: ByteArray, sig: String, currentVersion: String): String?

    /** Taille exacte + SHA-256 du fichier téléchargé (lecture en flux). */
    @JvmStatic external fun verifyFile(path: String, sha256: String, size: Long): Boolean

    /** [enabled] sans planter si la bibliothèque native manque. */
    fun safeEnabled(): Boolean = loaded && try {
        enabled()
    } catch (e: UnsatisfiedLinkError) {
        false
    }
}
