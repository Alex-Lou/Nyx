package io.nyx.browser

import android.graphics.Bitmap
import android.graphics.Canvas
import android.util.Log
import android.util.LruCache
import android.webkit.WebView
import java.util.WeakHashMap

/**
 * Aperçus des onglets pour la grille ([TabGrid]) : pris UNE fois quand on
 * quitte un onglet (`WebView.draw` dans une image réduite au quart, RGB 565),
 * gardés en mémoire seulement — jamais sur le disque, onglets privés
 * compris — dans un cache LRU borné en octets ([MAX_BYTES]).
 *
 * Images évincées ou remplacées : libérées (`recycle`) tout de suite, sauf
 * pendant que la grille est affichée ([pinned]) où elles attendent sa
 * fermeture (jamais une image libérée sous les yeux d'une vignette).
 *
 * Favicons des onglets (pastille des cartes) : petites copies ([ICON_PX]
 * px), mémoire seulement, oubliées avec l'onglet. Thread UI.
 */
class TabThumbnails {

    private val graveyard = ArrayList<Bitmap>()

    private val cache = object : LruCache<BrowserTab, Bitmap>(MAX_BYTES) {
        override fun sizeOf(key: BrowserTab, value: Bitmap): Int = value.allocationByteCount

        override fun entryRemoved(evicted: Boolean, key: BrowserTab, oldValue: Bitmap, newValue: Bitmap?) {
            if (oldValue !== newValue) release(oldValue)
        }
    }

    private val icons = WeakHashMap<BrowserTab, Bitmap>()

    /** Grille affichée : aucune image n'est libérée avant sa fermeture. */
    var pinned: Boolean = false
        set(value) {
            field = value
            if (!value) {
                for (b in graveyard) if (!b.isRecycled) b.recycle()
                graveyard.clear()
            }
        }

    private fun release(bitmap: Bitmap) {
        if (pinned) graveyard.add(bitmap) else if (!bitmap.isRecycled) bitmap.recycle()
    }

    fun get(tab: BrowserTab): Bitmap? = cache.get(tab)?.takeIf { !it.isRecycled }

    /**
     * Aperçu de [tab] tel qu'affiché (WebView attachée et mesurée). Rien en
     * plein écran vidéo ni pour un onglet en sommeil.
     */
    fun capture(tab: BrowserTab) {
        val webView = tab.webViewOrNull ?: return
        if (!webView.isAttachedToWindow || webView.width <= 0 || webView.height <= 0) return
        val w = (webView.width * SCALE).toInt().coerceAtLeast(1)
        val h = (webView.height * SCALE).toInt().coerceAtLeast(1)
        val bitmap = try {
            Bitmap.createBitmap(w, h, Bitmap.Config.RGB_565)
        } catch (e: OutOfMemoryError) {
            Log.w(TAG, "Aperçu abandonné (mémoire)", e)
            cache.evictAll()
            return
        } catch (e: IllegalArgumentException) {
            return
        }
        try {
            val canvas = Canvas(bitmap)
            canvas.scale(SCALE, SCALE)
            // Contenu visible seulement : la page défile sous la vue.
            canvas.translate(-webView.scrollX.toFloat(), -webView.scrollY.toFloat())
            webView.draw(canvas)
        } catch (e: RuntimeException) {
            Log.w(TAG, "Aperçu impossible", e)
            bitmap.recycle()
            return
        }
        cache.put(tab, bitmap)
    }

    /** Onglet fermé : aperçu et icône oubliés. */
    fun remove(tab: BrowserTab) {
        cache.remove(tab)
        icons.remove(tab)?.let { release(it) }
    }

    /** Aperçus des onglets privés oubliés (Nyx passe en arrière-plan, dernier privé fermé). */
    fun dropPrivate() {
        for (tab in cache.snapshot().keys) if (tab.isPrivate) cache.remove(tab)
    }

    /** Mémoire basse : tout est oublié (les cartes repassent en pastille + titre). */
    fun trim() {
        cache.evictAll()
    }

    // ── Favicons ─────────────────────────────────────────────────────────

    fun icon(tab: BrowserTab): Bitmap? = icons[tab]?.takeIf { !it.isRecycled }

    /** Favicon reçue par l'onglet : copie réduite, la précédente libérée. */
    fun setIcon(tab: BrowserTab, icon: Bitmap?) {
        if (icon == null || icon.isRecycled || icon.width <= 0 || icon.height <= 0) return
        // Toujours une copie à nous : l'image de la WebView ne nous appartient pas.
        val small: Bitmap = try {
            val scaled = Bitmap.createScaledBitmap(icon, ICON_PX, ICON_PX, true)
            if (scaled === icon) icon.copy(Bitmap.Config.ARGB_8888, false) ?: return else scaled
        } catch (e: RuntimeException) {
            return
        }
        icons.put(tab, small)?.let { release(it) }
    }

    /** Écran détruit : tout est libéré. */
    fun clear() {
        pinned = false
        cache.evictAll()
        for (b in icons.values) if (!b.isRecycled) b.recycle()
        icons.clear()
    }

    private companion object {
        const val TAG = "NyxThumbs"
        const val SCALE = 0.25f
        const val ICON_PX = 32

        /** ≈ 12 Mo d'aperçus (≈ 40 onglets sur un téléphone 1080p). */
        const val MAX_BYTES = 12 * 1024 * 1024
    }
}
