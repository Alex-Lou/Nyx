package io.nyx.browser

/**
 * Pont JNI « Adresses », « Sauvegarde du coffre » et « Envoyer à un
 * appareil » (`crates/nyx-ffi`, modules `vault_api::coffre` et
 * `jni_exports::coffre`). Toute la logique vit en Rust (`nyx-core`,
 * `vault`, `nyx-sync`) ; ces déclarations ne font que marshaller.
 *
 * Conventions : `String` vide = succès (ou « rien à faire »), listes et
 * résultats en JSON. Les méthodes marquées « bloquant » dérivent une clé
 * Argon2id (≈ 1 s) : jamais sur le thread UI.
 *
 * Ne jamais appeler ces méthodes si [loaded] est faux.
 */
object NyxCoffre {
    /** Même bibliothèque que [NyxCore] (chargée par son initialiseur). */
    val loaded: Boolean get() = NyxCore.loaded

    // Adresses (écran « Adresses »)
    @JvmStatic external fun addressesJson(): String?
    @JvmStatic external fun addressSave(json: String): String?
    @JvmStatic external fun addressDelete(uuid: String): Boolean
    @JvmStatic external fun addressOfferEnabled(): Boolean
    @JvmStatic external fun setAddressOfferEnabled(on: Boolean): Boolean

    // Adresses (remplissage, cf. AddressAutofill)
    @JvmStatic external fun addressBridge(): String?
    @JvmStatic external fun addressSuggest(sourceOrigin: String, topUrl: String, message: String, isPrivate: Boolean): String?
    @JvmStatic external fun addressFill(topUrl: String, message: String, uuid: String): String?
    @JvmStatic external fun addressOffer(sourceOrigin: String, topUrl: String, message: String, isPrivate: Boolean): String?
    @JvmStatic external fun addressSaveSubmitted(topUrl: String, message: String): Boolean

    // Sauvegarde du coffre (cf. BackupActivity)
    @JvmStatic external fun backupFileName(): String?
    @JvmStatic external fun backupCheck(passphrase: String, confirm: String): String?

    /** Bloquant : octets du fichier `.nyxbak`, `null` en cas d'échec. */
    @JvmStatic external fun backupExport(passphrase: String, confirm: String, includeHistory: Boolean): ByteArray?

    /** Bloquant : `{ok, message, applied}`. */
    @JvmStatic external fun backupRestore(data: ByteArray, passphrase: String): String?

    // Envoyer à un appareil (cf. SendTab, TabInbox)
    @JvmStatic external fun tabSend(deviceId: String, url: String, title: String): String?
    @JvmStatic external fun tabInboxUnseenJson(): String?
    @JvmStatic external fun tabInboxJson(): String?
    @JvmStatic external fun tabInboxTake(id: String): String?
    @JvmStatic external fun tabOutboxCount(): Int
}
