package io.nyx.browser

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build

/**
 * Famille WuOS : les fichiers téléchargés par Nyx s'ouvrent dans Fold-Up
 * (`app.foldup`), le gestionnaire de fichiers de la suite, s'il est installé
 * ET signé du certificat attendu, et s'il sait ouvrir ce type de fichier.
 * Sinon : comportement habituel (appli choisie par Android).
 */
object FoldUp {
    private const val PACKAGE = "app.foldup"
    private const val TORRENT_MIME = "application/x-bittorrent"
    /** Certificat de signature de Fold-Up (transmis par la session WuOS). */
    private const val CERT_SHA256 = "b19579a814360e69dc82b749149e11d1dab0ee647ed1ec8a8a9fa99f3d63aa66"

    private fun genuine(context: Context): Boolean {
        val pm = context.packageManager
        val expected = CERT_SHA256.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
        return runCatching {
            pm.getPackageInfo(PACKAGE, 0)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                pm.hasSigningCertificate(PACKAGE, expected, PackageManager.CERT_INPUT_SHA256)
            } else {
                @Suppress("DEPRECATION")
                val sigs = pm.getPackageInfo(PACKAGE, PackageManager.GET_SIGNATURES).signatures.orEmpty()
                sigs.isNotEmpty() && sigs.all {
                    java.security.MessageDigest.getInstance("SHA-256").digest(it.toByteArray()).contentEquals(expected)
                }
            }
        }.getOrDefault(false)
    }

    /**
     * Intention « ouvrir ce fichier » : vers Fold-Up s'il est là et le
     * prend en charge, sinon l'intention habituelle (choix d'Android).
     */
    fun viewIntent(context: Context, uri: Uri, mime: String, name: String = ""): Intent {
        // .torrent servi en « octet-stream » : type réel, pour que WuTorrent
        // (ou le client torrent choisi) le reconnaisse.
        val torrent = name.endsWith(".torrent", ignoreCase = true) || mime == TORRENT_MIME
        val type = if (torrent) TORRENT_MIME else mime
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, type)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        // Un torrent va au client torrent (choix d'Android), pas à Fold-Up.
        if (!torrent && genuine(context)) {
            val toFoldUp = Intent(view).setPackage(PACKAGE)
            if (toFoldUp.resolveActivity(context.packageManager) != null) return toFoldUp
        }
        return view
    }
}
