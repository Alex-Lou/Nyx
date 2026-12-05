package io.nyx.browser

/**
 * Pont JNI « Appareils liés » (`crates/nyx-ffi`, modules `sync_api` et
 * `jni_exports::sync`). Toute la logique vit en Rust (`nyx-sync`) ; ces
 * déclarations ne font que marshaller.
 *
 * Conventions : `String` vide = succès, sinon message affichable ; états et
 * listes en JSON. Les méthodes marquées « bloquant » font du réseau : ne
 * jamais les appeler sur le thread UI (passer par [SyncRepo]).
 */
object NyxSync {
    /** Même bibliothèque que [NyxCore] (chargée par son initialiseur). */
    val loaded: Boolean get() = NyxCore.loaded

    /** Bloquant : rejoint le PC du QR `nyxpair:v1:…` ; rend directement le résultat (aucun code à comparer). */
    @JvmStatic external fun pairBegin(offer: String, deviceName: String): String?

    /**
     * Bloquant : saisie du code à 6 chiffres (adresse `ip[:port]` facultative,
     * sinon recherche mDNS) ; rend le code de vérification à confirmer.
     */
    @JvmStatic external fun pairBeginCode(code: String, address: String, deviceName: String): String?

    /** Bloquant : réponse à « Le code de l'ordinateur est-il … ? », rend le résultat final. */
    @JvmStatic external fun pairConfirm(yes: Boolean): String?

    @JvmStatic external fun pairCancel()

    /** Bloquant (~3 s de découverte mDNS + sessions). */
    @JvmStatic external fun syncNow(): String?

    @JvmStatic external fun devicesJson(): String?
    @JvmStatic external fun setDeviceName(name: String): String?
    @JvmStatic external fun revoke(deviceId: String): String?
    @JvmStatic external fun lastSync(): String?
}
