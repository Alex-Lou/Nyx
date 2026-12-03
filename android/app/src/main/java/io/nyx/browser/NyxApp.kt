package io.nyx.browser

import android.app.Application

/**
 * Démarrage de l'app : thème, puis NyxGuard ([NyxGuardAndroid]) — moteur
 * relu depuis son cache ou reconstruit (EasyList + EasyPrivacy intégrées,
 * listes téléchargées) hors du thread UI. En attendant, seules les règles
 * intégrées de NyxGuard filtrent.
 */
class NyxApp : Application() {

    override fun onCreate() {
        super.onCreate()
        // « Suivre WuOS » : dernière palette connue, puis relecture en fond.
        WuLook.restore(this)
        NyxTheme.init(this)
        NyxGuardAndroid.init(this)
    }
}
