package io.nyx.browser

import android.app.Application

/**
 * Démarrage de l'app : thème, puis NyxGuard ([NyxGuardAndroid]) — moteur
 * relu depuis son cache ou reconstruit (EasyList + EasyPrivacy intégrées,
 * listes téléchargées) hors du thread UI. En attendant, seules les règles
 * intégrées de NyxGuard filtrent. Avant tout : journal de diagnostic
 * ([NyxLog]) et capture des plantages ([NyxCrash]).
 */
class NyxApp : Application() {

    override fun onCreate() {
        super.onCreate()
        // Journal de diagnostic d'abord : plantages Java capturés dès ici,
        // fin anormale précédente relue en fond (cf. NyxLog, NyxCrash).
        NyxLog.init(this)
        NyxCrash.install(this)
        // « Suivre WuOS » : dernière palette connue, puis relecture en fond.
        WuLook.restore(this)
        NyxTheme.init(this)
        NyxGuardAndroid.init(this)
    }
}
