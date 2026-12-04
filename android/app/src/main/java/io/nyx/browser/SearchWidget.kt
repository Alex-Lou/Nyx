package io.nyx.browser

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.net.Uri
import android.util.Log
import android.view.View
import android.widget.RemoteViews
import androidx.core.graphics.ColorUtils

/**
 * Widget « Rechercher avec Nyx » pour les lanceurs Android autres que
 * WuOS (WuOS dessine sa propre carte depuis [ShortcutsProvider]) : pilule
 * de verre avec micro et QR (4×1), ou pilule + quatre raccourcis (4×2,
 * [SearchWidgetShortcuts]).
 *
 * Aucune mise à jour périodique (`updatePeriodMillis = 0`) : redessiné
 * quand le système le demande et quand les raccourcis changent
 * ([refresh]). Couleurs de [NyxTheme] (Nyx ou WuOS) au moment du dessin.
 * Toucher la pilule ouvre Nyx sur la barre d'adresse ([SearchIntents]).
 */
open class SearchWidget : AppWidgetProvider() {

    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        if (ids.isEmpty()) return
        val views = build(context, withShortcuts = false)
        for (id in ids) manager.updateAppWidget(id, views)
    }

    companion object {
        private const val TAG = "NyxWidget"
        private const val TILES = 4
        private const val RC_SEARCH = 1
        private const val RC_VOICE = 2
        private const val RC_QR = 3
        private const val RC_TILE = 10

        private val TILE_ICONS = intArrayOf(R.id.widget_tile_icon_0, R.id.widget_tile_icon_1, R.id.widget_tile_icon_2, R.id.widget_tile_icon_3)
        private val TILE_NAMES = intArrayOf(R.id.widget_tile_name_0, R.id.widget_tile_name_1, R.id.widget_tile_name_2, R.id.widget_tile_name_3)
        private val TILE_BOXES = intArrayOf(R.id.widget_tile_0, R.id.widget_tile_1, R.id.widget_tile_2, R.id.widget_tile_3)

        /** Raccourcis (ou palette) changés : widgets posés redessinés, rien sinon. */
        fun refresh(context: Context) {
            val app = context.applicationContext
            val manager = try {
                AppWidgetManager.getInstance(app)
            } catch (e: RuntimeException) {
                null
            } ?: return
            try {
                val small = manager.getAppWidgetIds(ComponentName(app, SearchWidget::class.java))
                if (small.isNotEmpty()) {
                    val views = build(app, withShortcuts = false)
                    for (id in small) manager.updateAppWidget(id, views)
                }
                val big = manager.getAppWidgetIds(ComponentName(app, SearchWidgetShortcuts::class.java))
                if (big.isNotEmpty()) {
                    val views = build(app, withShortcuts = true)
                    for (id in big) manager.updateAppWidget(id, views)
                }
            } catch (e: RuntimeException) {
                Log.w(TAG, "Widget non redessiné", e)
            }
        }

        internal fun build(context: Context, withShortcuts: Boolean): RemoteViews {
            val p = NyxTheme.of(context)
            val layout = if (withShortcuts) R.layout.widget_search_shortcuts else R.layout.widget_search
            val views = RemoteViews(context.packageName, layout)

            // Verre : surface translucide, liseré fin.
            val pillBg = if (withShortcuts) ColorUtils.blendARGB(p.surface, p.text, 0.06f) else p.surface
            views.setInt(R.id.widget_pill_bg, "setColorFilter", pillBg)
            views.setInt(R.id.widget_pill_bg, "setImageAlpha", 0xCC)
            views.setInt(R.id.widget_pill_edge, "setColorFilter", p.line)
            views.setTextColor(R.id.widget_label, p.text2)
            views.setInt(R.id.widget_mic, "setColorFilter", p.icon)
            views.setInt(R.id.widget_qr, "setColorFilter", p.icon)

            views.setOnClickPendingIntent(R.id.widget_pill, search(context, RC_SEARCH, null))
            views.setOnClickPendingIntent(R.id.widget_mic, search(context, RC_VOICE, SearchIntents.EXTRA_VOICE))
            views.setOnClickPendingIntent(R.id.widget_qr, search(context, RC_QR, SearchIntents.EXTRA_QR))

            if (withShortcuts) {
                views.setInt(R.id.widget_panel_bg, "setColorFilter", p.bg)
                views.setInt(R.id.widget_panel_bg, "setImageAlpha", 0x9E)
                views.setInt(R.id.widget_panel_edge, "setColorFilter", p.line)
                fillTiles(context, views, p)
            }
            return views
        }

        private fun fillTiles(context: Context, views: RemoteViews, p: NyxPalette) {
            val snap = HomeShortcuts.snapshot(context)
            val size = (40 * context.resources.displayMetrics.density).toInt().coerceAtLeast(16)
            for (i in 0 until TILES) {
                val item = snap.items.getOrNull(i)
                if (item == null) {
                    views.setViewVisibility(TILE_BOXES[i], View.INVISIBLE)
                    continue
                }
                views.setViewVisibility(TILE_BOXES[i], View.VISIBLE)
                views.setImageViewBitmap(TILE_ICONS[i], tileBitmap(item, snap.icon(item), size, p))
                views.setTextViewText(TILE_NAMES[i], item.title)
                views.setTextColor(TILE_NAMES[i], p.text)
                views.setContentDescription(TILE_BOXES[i], item.title)
                val open = Intent(Intent.ACTION_VIEW, Uri.parse(item.url))
                    .setClass(context, MainActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                views.setOnClickPendingIntent(
                    TILE_BOXES[i],
                    PendingIntent.getActivity(context, RC_TILE + i, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE),
                )
            }
        }

        private fun search(context: Context, requestCode: Int, flag: String?): PendingIntent {
            val intent = Intent(SearchIntents.ACTION_SEARCH)
                .setClass(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (flag != null) intent.putExtra(flag, true)
            return PendingIntent.getActivity(context, requestCode, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        }

        /** Rond de verre : icône du site, sinon l'initiale sur sa couleur. */
        private fun tileBitmap(item: HomeShortcut, icon: ByteArray?, size: Int, p: NyxPalette): Bitmap {
            val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bitmap)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG)
            val r = size / 2f
            paint.color = ColorUtils.setAlphaComponent(p.surface, 0xD9)
            canvas.drawCircle(r, r, r - 1, paint)
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 1f.coerceAtLeast(size / 40f)
            paint.color = p.line
            canvas.drawCircle(r, r, r - 1, paint)
            paint.style = Paint.Style.FILL
            val decoded = icon?.let {
                try {
                    BitmapFactory.decodeByteArray(it, 0, it.size)
                } catch (e: RuntimeException) {
                    null
                }
            }
            if (decoded != null) {
                val inset = size * 0.22f
                canvas.drawBitmap(decoded, null, RectF(inset, inset, size - inset, size - inset), Paint(Paint.FILTER_BITMAP_FLAG))
                decoded.recycle()
            } else {
                paint.color = item.color
                paint.typeface = Typeface.DEFAULT_BOLD
                paint.textSize = size * 0.38f
                paint.textAlign = Paint.Align.CENTER
                val letter = item.title.trim().firstOrNull()?.uppercaseChar()?.toString() ?: "•"
                val bounds = Rect()
                paint.getTextBounds(letter, 0, letter.length, bounds)
                canvas.drawText(letter, r, r + bounds.height() / 2f, paint)
            }
            return bitmap
        }
    }
}

/** Variante 4×2 : pilule + quatre raccourcis. */
class SearchWidgetShortcuts : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        if (ids.isEmpty()) return
        val views = SearchWidget.build(context, withShortcuts = true)
        for (id in ids) manager.updateAppWidget(id, views)
    }
}
