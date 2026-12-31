package io.nyx.browser

import android.annotation.SuppressLint
import android.app.PictureInPictureParams
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.TrackSelectionParameters
import androidx.media3.common.Tracks
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaSession
import androidx.media3.ui.PlayerView
import java.util.Locale

/**
 * Lecteur Nyx : une vidéo de la page, seule, dans le lecteur d'Android
 * (Media3 ExoPlayer) aux couleurs de Nyx. Ouvert par [LecteurNyx.Ui].
 *
 * · Réseau : User-Agent de la WebView et Referer = la page, JAMAIS de
 *   cookies (aucun `CookieHandler` dans Nyx ; `HttpURLConnection` n'en
 *   envoie donc aucun) ; pas de redirection https → http.
 * · Rien sur le disque : aucun cache de fichiers, seule la mémoire tampon
 *   du lecteur, bornée ([loadControl]).
 * · Cycle de vie : lecteur créé en `onStart`, libéré en `onStop` (un seul
 *   `release()`, écouteur retiré). En petite fenêtre l'écran est seulement
 *   en pause : la lecture continue ; la fermer arrête tout.
 *   `configChanges` : rotation et petite fenêtre ne recréent rien.
 * · Minuteries (masquage des commandes, horloge) sur un seul `Handler`,
 *   vidé en `onStop` / `onDestroy` ; l'horloge ne tourne que commandes
 *   visibles. Écran gardé allumé seulement pendant la lecture.
 * · Échec (401/403, lien expiré, format…) : retour au navigateur avec
 *   [LecteurNyx.ACTION_FAILED] → bulle « Cette vidéo se lit seulement sur
 *   le site ».
 *
 * Lecture écran éteint : non (elle demanderait un service de premier plan
 * et une notification) ; la petite fenêtre couvre « faire autre chose ».
 */
@androidx.annotation.OptIn(markerClass = [UnstableApi::class])
class LecteurActivity : AppCompatActivity() {

    /** Vidéo demandée, lue dans l'intent (adresses http(s) vérifiées). */
    private class Stream(
        val url: String,
        val type: FluxType,
        val referer: String,
        val userAgent: String,
        val title: String,
        val host: String,
        val key: String,
    )

    /** Piste vidéo proposée dans « Qualité ». */
    private class Quality(val group: Tracks.Group, val index: Int, val height: Int)

    private var stream: Stream? = null
    private var player: ExoPlayer? = null
    private var session: MediaSession? = null

    private lateinit var playerView: PlayerView
    private lateinit var controls: FrameLayout
    private lateinit var titleView: TextView
    private lateinit var domainView: TextView
    private lateinit var playPause: ImageButton
    private lateinit var seek: SeekBar
    private lateinit var timePos: TextView
    private lateinit var timeDur: TextView
    private lateinit var speedChip: TextView
    private lateinit var qualityChip: TextView
    private lateinit var subChip: TextView
    private lateinit var fullscreenButton: ImageButton
    private lateinit var feedback: TextView

    // Un seul Handler (aucun Context) : tout ce qui y est posté est retiré
    // en onStop / onDestroy, rien ne retient l'écran au-delà.
    private val handler = Handler(Looper.getMainLooper())
    private val hideControls = Runnable { showControls(false) }
    private val hideFeedback = Runnable { if (::feedback.isInitialized) feedback.visibility = View.GONE }
    private val tick = object : Runnable {
        override fun run() {
            updateProgress()
            if (controlsShown && player?.isPlaying == true) handler.postDelayed(this, TICK_MS)
        }
    }

    /** Reprise après onStop / onStart (et recréation de l'écran). */
    private var resumePosition = C.TIME_UNSET
    private var resumePlay = true
    private var speedIndex = 0
    private var trackParams: TrackSelectionParameters? = null
    /** Hauteur choisie dans « Qualité » (`null` : Auto). */
    private var chosenHeight: Int? = null

    private var controlsShown = true
    private var userSeeking = false
    private var keepOn = false
    private var landscape = false
    private var failed = false
    /** Entré en petite fenêtre, pas encore revenu en plein écran. */
    private var pipSession = false

    private val listener = object : Player.Listener {
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            renderPlayPause()
            updatePipParams()
            if (isPlaying) {
                scheduleHide()
                if (controlsShown) {
                    handler.removeCallbacks(tick)
                    handler.post(tick)
                }
            }
        }

        override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
            renderPlayPause()
            renderKeepScreen()
            // Mis en pause (casque débranché, appel…) : commandes visibles.
            if (!playWhenReady && !isInPictureInPictureMode) showControls(true)
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            renderPlayPause()
            renderKeepScreen()
            if (playbackState == Player.STATE_ENDED) showControls(true)
            if (playbackState == Player.STATE_READY && controlsShown) updateProgress()
        }

        override fun onPlayerError(error: PlaybackException) = onError(error)

        override fun onTracksChanged(tracks: Tracks) = renderTrackChips()

        override fun onVideoSizeChanged(videoSize: VideoSize) = updatePipParams()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val s = readStream(intent)
        if (s == null) {
            finish()
            return
        }
        stream = s
        if (savedInstanceState != null) {
            resumePosition = savedInstanceState.getLong(STATE_POSITION, C.TIME_UNSET)
            resumePlay = savedInstanceState.getBoolean(STATE_PLAY, true)
            speedIndex = savedInstanceState.getInt(STATE_SPEED, 0).coerceIn(SPEEDS.indices)
        }
        WindowCompat.setDecorFitsSystemWindows(window, false)
        setContentView(buildUi())
        bindTexts(s)
        immersive()
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = goBack()
        })
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        // Autre vidéo choisie pendant la petite fenêtre : nouveau lecteur
        // (en-têtes propres à la page), sans reprendre l'ancienne position.
        val s = readStream(intent) ?: return
        setIntent(intent)
        releasePlayer()
        stream = s
        resumePosition = C.TIME_UNSET
        resumePlay = true
        trackParams = null
        chosenHeight = null
        failed = false
        bindTexts(s)
        if (lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) initPlayer()
        showControls(true)
    }

    override fun onStart() {
        super.onStart()
        initPlayer()
    }

    override fun onResume() {
        super.onResume()
        if (!isInPictureInPictureMode) pipSession = false
        immersive()
    }

    override fun onStop() {
        super.onStop()
        releasePlayer()
        handler.removeCallbacksAndMessages(null)
        // Petite fenêtre fermée (glissée hors de l'écran, croix) : fini.
        if (pipSession) {
            pipSession = false
            finishPlayer()
        }
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        if (::controls.isInitialized) controls.animate().cancel()
        releasePlayer()
        super.onDestroy()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        val p = player
        outState.putLong(STATE_POSITION, if (p != null && !p.isCurrentMediaItemLive) p.currentPosition else resumePosition)
        outState.putBoolean(STATE_PLAY, p?.playWhenReady ?: resumePlay)
        outState.putInt(STATE_SPEED, speedIndex)
    }

    // ── Lecteur ────────────────────────────────────────────────────────

    private fun initPlayer() {
        if (player != null || failed) return
        val s = stream ?: return
        val http = DefaultHttpDataSource.Factory()
            .setUserAgent(s.userAgent.ifEmpty { null })
            .setDefaultRequestProperties(if (s.referer.isNotEmpty()) mapOf("Referer" to s.referer) else emptyMap())
            .setConnectTimeoutMs(CONNECT_TIMEOUT_MS)
            .setReadTimeoutMs(READ_TIMEOUT_MS)
            .setAllowCrossProtocolRedirects(false)
        val audio = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE)
            .build()
        val p = ExoPlayer.Builder(this)
            .setMediaSourceFactory(DefaultMediaSourceFactory(http))
            .setLoadControl(loadControl())
            .setAudioAttributes(audio, true)
            .setHandleAudioBecomingNoisy(true)
            .setSeekBackIncrementMs(SEEK_MS)
            .setSeekForwardIncrementMs(SEEK_MS)
            .build()
        player = p
        p.addListener(listener)
        trackParams?.let { p.trackSelectionParameters = it }
        p.setPlaybackSpeed(SPEEDS[speedIndex])
        val item = mediaItem(s)
        if (resumePosition != C.TIME_UNSET) p.setMediaItem(item, resumePosition) else p.setMediaItem(item)
        p.playWhenReady = resumePlay
        p.prepare()
        playerView.player = p
        // Session média : commandes lecture / pause de la petite fenêtre et
        // du casque. Identifiant unique (un ancien écran peut finir après).
        session = try {
            MediaSession.Builder(this, p).setId("nyx-lecteur-" + SystemClock.elapsedRealtimeNanos()).build()
        } catch (e: RuntimeException) {
            null
        }
        renderPlayPause()
        renderSpeed()
        renderTrackChips()
        updateProgress()
    }

    /** Un seul `release()` par lecteur ; état gardé pour la reprise. */
    private fun releasePlayer() {
        val p = player ?: return
        player = null
        resumePosition = if (p.isCurrentMediaItemLive) C.TIME_UNSET else p.currentPosition
        resumePlay = p.playWhenReady
        trackParams = p.trackSelectionParameters
        session?.release()
        session = null
        if (::playerView.isInitialized) playerView.player = null
        p.removeListener(listener)
        p.release()
        handler.removeCallbacks(tick)
        handler.removeCallbacks(hideControls)
        renderKeepScreen()
    }

    /**
     * Mémoire tampon bornée : 15 à 40 s d'avance, 32 Mo au plus, rien
     * gardé derrière la position (pas de « back buffer »).
     */
    private fun loadControl(): DefaultLoadControl = DefaultLoadControl.Builder()
        .setBufferDurationsMs(MIN_BUFFER_MS, MAX_BUFFER_MS, START_BUFFER_MS, REBUFFER_MS)
        .setTargetBufferBytes(TARGET_BUFFER_BYTES)
        .setPrioritizeTimeOverSizeThresholds(false)
        .build()

    private fun mediaItem(s: Stream): MediaItem = MediaItem.Builder()
        .setUri(s.url)
        .setMimeType(
            when (s.type) {
                FluxType.HLS -> MimeTypes.APPLICATION_M3U8
                FluxType.DASH -> MimeTypes.APPLICATION_MPD
                FluxType.MP4 -> MimeTypes.VIDEO_MP4
                FluxType.WEBM -> MimeTypes.VIDEO_WEBM
            },
        )
        .setMediaMetadata(MediaMetadata.Builder().setTitle(s.title).setArtist(s.host).build())
        .build()

    private fun onError(error: PlaybackException) {
        val p = player
        // Direct pris de vitesse : on repart du bord du direct.
        if (error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW && p != null) {
            p.seekToDefaultPosition()
            p.prepare()
            return
        }
        if (failed) return
        failed = true
        var http = 0
        var cause: Throwable? = error
        var depth = 0
        while (cause != null && depth++ < 12) {
            if (cause is HttpDataSource.InvalidResponseCodeException) {
                http = cause.responseCode
                break
            }
            cause = cause.cause
        }
        val s = stream
        NyxLog.w(NyxLog.RESEAU, "Lecteur Nyx : lecture refusée (${error.getErrorCodeName()}, HTTP $http, ${s?.type?.label ?: "?"}) sur ${NyxLog.host(s?.referer, false)}")
        releasePlayer()
        disarmPip()
        val back = Intent(this, MainActivity::class.java)
            .setAction(LecteurNyx.ACTION_FAILED)
            .addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION)
            .putExtra(LecteurNyx.EXTRA_HTTP, http)
            .putExtra(LecteurNyx.EXTRA_FORMAT, s?.type?.name)
            .putExtra(LecteurNyx.EXTRA_ERROR, error.errorCode)
            .putExtra(LecteurNyx.EXTRA_KEY, s?.key)
        try {
            startActivity(back)
        } catch (e: ActivityNotFoundException) {
            NyxToast.show(this, R.string.lecteur_fail_title)
        }
        finishPlayer()
    }

    // ── Retour, petite fenêtre ─────────────────────────────────────────

    /**
     * Retour à la page, au même endroit (l'onglet n'a pas bougé). Après la
     * petite fenêtre, le lecteur vit dans sa propre tâche : le navigateur
     * est ramené devant d'abord.
     */
    private fun goBack() {
        // Quitter n'est pas « partir en petite fenêtre » (Android 12+ : entrée auto).
        player?.pause()
        disarmPip()
        if (isTaskRoot) {
            try {
                // Sans « action de l'utilisateur » : ni onUserLeaveHint ni petite
                // fenêtre automatique en passant la main au navigateur.
                startActivity(
                    Intent(this, MainActivity::class.java)
                        .setAction(LecteurNyx.ACTION_RETURN)
                        .addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION),
                )
            } catch (e: ActivityNotFoundException) {
                // Rien : on ferme quand même.
            }
        }
        finishPlayer()
    }

    private fun finishPlayer() {
        if (isFinishing) return
        if (isTaskRoot) finishAndRemoveTask() else finish()
    }

    private fun pipSupported(): Boolean =
        packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)

    private fun pipParams(): PictureInPictureParams {
        val b = PictureInPictureParams.Builder()
        val size = player?.videoSize
        if (size != null) VideoPip.aspect(size.width, size.height)?.let { b.setAspectRatio(it) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // Android 12+ : quitter l'appli pendant la lecture → petite fenêtre.
            b.setAutoEnterEnabled(player?.isPlaying == true)
            b.setSeamlessResizeEnabled(true)
        }
        return b.build()
    }

    /** Entrée automatique en petite fenêtre coupée (on quitte le lecteur). */
    private fun disarmPip() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || !pipSupported()) return
        try {
            setPictureInPictureParams(PictureInPictureParams.Builder().setAutoEnterEnabled(false).build())
        } catch (e: IllegalStateException) {
            // Petite fenêtre refusée pour Nyx : rien à couper.
        } catch (e: IllegalArgumentException) {
            // Idem.
        }
    }

    private fun updatePipParams() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || isFinishing || !pipSupported()) return
        try {
            setPictureInPictureParams(pipParams())
        } catch (e: IllegalStateException) {
            // Petite fenêtre refusée pour Nyx dans les réglages d'Android.
        } catch (e: IllegalArgumentException) {
            // Format hors bornes malgré tout.
        }
    }

    private fun enterPip() {
        if (!pipSupported() || isFinishing) return
        try {
            enterPictureInPictureMode(pipParams())
        } catch (e: IllegalStateException) {
            // Refusée (réglage d'Android) : on reste en plein écran.
        } catch (e: IllegalArgumentException) {
            // Idem.
        }
    }

    /** Avant Android 12 : bouton d'accueil pendant la lecture → petite fenêtre. */
    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S && player?.isPlaying == true) enterPip()
    }

    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        if (isInPictureInPictureMode) {
            pipSession = true
            handler.removeCallbacks(hideControls)
            handler.removeCallbacks(tick)
            controls.animate().cancel()
            controls.visibility = View.GONE
            controlsShown = false
            feedback.visibility = View.GONE
        } else if (lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) {
            showControls(true)
        }
    }

    // ── Interface ──────────────────────────────────────────────────────

    private fun readStream(intent: Intent?): Stream? {
        val url = intent?.getStringExtra(EXTRA_URL) ?: return null
        if (!url.startsWith("https://") && !url.startsWith("http://")) return null
        val type = FluxType.byName(intent.getStringExtra(EXTRA_TYPE)) ?: return null
        val referer = intent.getStringExtra(EXTRA_REFERER).orEmpty()
            .takeIf { it.startsWith("https://") || it.startsWith("http://") }.orEmpty()
        val host = Uri.parse(referer.ifEmpty { url }).host.orEmpty().removePrefix("www.")
        return Stream(
            url = url,
            type = type,
            referer = referer,
            userAgent = intent.getStringExtra(EXTRA_UA).orEmpty(),
            title = intent.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { host }.take(200),
            host = host,
            key = intent.getStringExtra(EXTRA_KEY).orEmpty(),
        )
    }

    private fun bindTexts(s: Stream) {
        titleView.text = s.title
        domainView.text = s.host
    }

    private fun immersive() {
        WindowInsetsControllerCompat(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()

    @SuppressLint("ClickableViewAccessibility")
    private fun buildUi(): View {
        val p = NyxTheme.of(this)
        val root = FrameLayout(this).apply { setBackgroundColor(Color.BLACK) }
        val match = FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)

        playerView = PlayerView(this).apply {
            useController = false
            setShowBuffering(PlayerView.SHOW_BUFFERING_WHEN_PLAYING)
            setShutterBackgroundColor(Color.BLACK)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        root.addView(playerView, match)

        // Toucher : commandes ; double toucher à gauche / à droite : −10 / +10 s.
        val touch = View(this)
        val detector = GestureDetector(this, object : GestureDetector.SimpleOnGestureListener() {
            override fun onDown(e: MotionEvent): Boolean = true

            override fun onSingleTapConfirmed(e: MotionEvent): Boolean {
                showControls(!controlsShown)
                return true
            }

            override fun onDoubleTap(e: MotionEvent): Boolean {
                seekBy(forward = e.x >= touch.width / 2f)
                return true
            }
        })
        touch.setOnTouchListener { _, e -> detector.onTouchEvent(e) }
        root.addView(touch, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        feedback = TextView(this).apply {
            textSize = 15f
            setTextColor(Color.WHITE)
            setPadding(dp(14), dp(8), dp(14), dp(8))
            background = NyxTheme.rounded(this@LecteurActivity, 0x8C000000.toInt(), 0, 18f)
            visibility = View.GONE
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        root.addView(feedback, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER))

        controls = FrameLayout(this)
        root.addView(controls, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        ViewCompat.setOnApplyWindowInsetsListener(controls) { v, insets ->
            val bars = insets.getInsetsIgnoringVisibility(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            insets
        }

        // Haut : retour, titre et domaine, petite fenêtre.
        val top = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(10), dp(12), dp(18))
            background = GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, intArrayOf(0xCC000000.toInt(), 0))
        }
        top.addView(iconButton(R.drawable.ic_back, R.string.lecteur_back, 40) { goBack() })
        val titles = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(10), 0, dp(10), 0)
        }
        titleView = TextView(this).apply {
            textSize = 14f
            setTextColor(Color.WHITE)
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            NyxTheme.font(this, p, bold = true)
        }
        domainView = TextView(this).apply {
            textSize = 12f
            setTextColor(0xFFAAAABB.toInt())
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            NyxTheme.font(this, p)
        }
        titles.addView(titleView)
        titles.addView(domainView)
        top.addView(titles, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        val pip = iconButton(R.drawable.ic_lecteur_pip, R.string.lecteur_pip, 40) { enterPip() }
        if (!pipSupported()) pip.visibility = View.GONE
        top.addView(pip)
        controls.addView(top, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP))

        // Milieu : −10, lecture / pause, +10.
        val middle = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        middle.addView(textButton(getString(R.string.lecteur_seek_back).substringBefore(' '), R.string.lecteur_rewind) { seekBy(forward = false) })
        playPause = iconButton(R.drawable.ic_lecteur_pause, R.string.lecteur_pause, 64) { togglePlay() }.apply {
            background = round(0x26FFFFFF)
            setPadding(dp(18), dp(18), dp(18), dp(18))
        }
        middle.addView(playPause, LinearLayout.LayoutParams(dp(64), dp(64)).apply { marginStart = dp(28); marginEnd = dp(28) })
        middle.addView(textButton(getString(R.string.lecteur_seek_forward).substringBefore(' '), R.string.lecteur_forward) { seekBy(forward = true) })
        controls.addView(middle, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER))

        // Bas : lecture propre, progression, temps, vitesse / qualité / sous-titres, plein écran.
        val bottom = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(14), dp(24), dp(14), dp(16))
            background = GradientDrawable(GradientDrawable.Orientation.BOTTOM_TOP, intArrayOf(0xCC000000.toInt(), 0))
        }
        bottom.addView(
            LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(View(this@LecteurActivity).apply { background = round(p.accent) }, LinearLayout.LayoutParams(dp(7), dp(7)).apply { marginEnd = dp(6) })
                addView(TextView(this@LecteurActivity).apply {
                    setText(R.string.lecteur_clean)
                    textSize = 12f
                    setTextColor(p.accent)
                    NyxTheme.font(this, p)
                })
            },
        )
        seek = SeekBar(this).apply {
            max = SEEK_MAX
            progressTintList = ColorStateList.valueOf(p.accent)
            secondaryProgressTintList = ColorStateList.valueOf(0x55FFFFFF)
            progressBackgroundTintList = ColorStateList.valueOf(0x33FFFFFF)
            thumbTintList = ColorStateList.valueOf(Color.WHITE)
            contentDescription = getString(R.string.lecteur_progress)
            setOnSeekBarChangeListener(seekListener)
        }
        bottom.addView(seek, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(36)).apply { topMargin = dp(6) })
        val times = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        timePos = clockText()
        timeDur = clockText()
        times.addView(timePos, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        times.addView(timeDur)
        bottom.addView(times, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(16); marginEnd = dp(16) })
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        speedChip = chip { cycleSpeed() }
        qualityChip = chip { pickQuality() }
        subChip = chip { pickSubtitles() }.apply { setText(R.string.lecteur_subtitles) }
        val chips = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        for (c in listOf(speedChip, qualityChip, subChip)) {
            chips.addView(c, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(36)).apply { marginEnd = dp(6) })
        }
        row.addView(chips, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        fullscreenButton = iconButton(R.drawable.ic_lecteur_fullscreen, R.string.lecteur_fullscreen, 40) { toggleLandscape() }
        row.addView(fullscreenButton)
        bottom.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(8) })
        controls.addView(bottom, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM))

        renderSpeed()
        qualityChip.visibility = View.GONE
        subChip.visibility = View.GONE
        return root
    }

    private val seekListener = object : SeekBar.OnSeekBarChangeListener {
        override fun onProgressChanged(bar: SeekBar, progress: Int, fromUser: Boolean) {
            if (!fromUser) return
            val duration = player?.duration ?: return
            if (duration > 0) timePos.text = FluxRules.formatClock(duration * progress / SEEK_MAX)
        }

        override fun onStartTrackingTouch(bar: SeekBar) {
            userSeeking = true
            handler.removeCallbacks(hideControls)
        }

        override fun onStopTrackingTouch(bar: SeekBar) {
            userSeeking = false
            val p = player
            if (p != null && p.duration > 0) p.seekTo(p.duration * bar.progress / SEEK_MAX)
            scheduleHide()
        }
    }

    private fun round(color: Int): GradientDrawable = GradientDrawable().apply {
        shape = GradientDrawable.OVAL
        setColor(color)
    }

    private fun iconButton(icon: Int, label: Int, sizeDp: Int, onClick: () -> Unit): ImageButton = ImageButton(this).apply {
        setImageResource(icon)
        imageTintList = ColorStateList.valueOf(Color.WHITE)
        background = round(0x14FFFFFF)
        contentDescription = getString(label)
        val pad = dp(sizeDp / 5)
        setPadding(pad, pad, pad, pad)
        scaleType = android.widget.ImageView.ScaleType.FIT_CENTER
        layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
        setOnClickListener {
            onClick()
            scheduleHide()
        }
    }

    private fun textButton(text: String, label: Int, onClick: () -> Unit): TextView = TextView(this).apply {
        this.text = text
        textSize = 13f
        setTextColor(Color.WHITE)
        gravity = Gravity.CENTER
        background = round(0x59000000)
        contentDescription = getString(label)
        isClickable = true
        isFocusable = true
        layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
        setOnClickListener {
            onClick()
            scheduleHide()
        }
    }

    private fun chip(onClick: () -> Unit): TextView = TextView(this).apply {
        textSize = 13f
        setTextColor(Color.WHITE)
        gravity = Gravity.CENTER
        setPadding(dp(11), 0, dp(11), 0)
        background = NyxTheme.rounded(this@LecteurActivity, Color.TRANSPARENT, 0x2EFFFFFF, 16f)
        isClickable = true
        isFocusable = true
        maxLines = 1
        setOnClickListener {
            onClick()
            scheduleHide()
        }
    }

    private fun clockText(): TextView = TextView(this).apply {
        textSize = 12f
        setTextColor(0xFFCCCCDD.toInt())
        text = FluxRules.formatClock(0)
        NyxTheme.digits(this, NyxTheme.of(this@LecteurActivity))
    }

    // ── Commandes ──────────────────────────────────────────────────────

    /** Commandes montrées (masquées d'elles-mêmes après [HIDE_MS] en lecture). */
    private fun showControls(show: Boolean) {
        if (!::controls.isInitialized) return
        if (show && isInPictureInPictureMode) return
        controlsShown = show
        handler.removeCallbacks(hideControls)
        handler.removeCallbacks(tick)
        controls.animate().cancel()
        if (show) {
            controls.visibility = View.VISIBLE
            controls.animate().alpha(1f).setDuration(FADE_MS).start()
            updateProgress()
            handler.post(tick)
            scheduleHide()
        } else {
            controls.animate().alpha(0f).setDuration(FADE_MS).withEndAction { controls.visibility = View.GONE }.start()
        }
    }

    private fun scheduleHide() {
        handler.removeCallbacks(hideControls)
        if (controlsShown && !userSeeking && player?.isPlaying == true) handler.postDelayed(hideControls, HIDE_MS)
    }

    private fun togglePlay() {
        val p = player ?: return
        when {
            p.playbackState == Player.STATE_ENDED -> {
                p.seekToDefaultPosition()
                p.play()
            }
            p.playWhenReady -> p.pause()
            else -> p.play()
        }
    }

    private fun seekBy(forward: Boolean) {
        val p = player ?: return
        if (!p.isCurrentMediaItemSeekable) return
        if (forward) p.seekForward() else p.seekBack()
        feedback.setText(if (forward) R.string.lecteur_seek_forward else R.string.lecteur_seek_back)
        (feedback.layoutParams as? FrameLayout.LayoutParams)?.let {
            it.gravity = Gravity.CENTER_VERTICAL or (if (forward) Gravity.END else Gravity.START)
            it.marginStart = dp(48)
            it.marginEnd = dp(48)
            feedback.layoutParams = it
        }
        feedback.visibility = View.VISIBLE
        handler.removeCallbacks(hideFeedback)
        handler.postDelayed(hideFeedback, FEEDBACK_MS)
        if (controlsShown) updateProgress()
    }

    private fun cycleSpeed() {
        speedIndex = (speedIndex + 1) % SPEEDS.size
        player?.setPlaybackSpeed(SPEEDS[speedIndex])
        renderSpeed()
    }

    private fun renderSpeed() {
        if (!::speedChip.isInitialized) return
        speedChip.text = getString(R.string.lecteur_speed, SPEED_LABELS[speedIndex])
        chipOn(speedChip, speedIndex != 0)
    }

    private fun chipOn(chip: TextView, on: Boolean) {
        val accent = NyxTheme.of(this).accent
        chip.setTextColor(if (on) accent else Color.WHITE)
        chip.background = NyxTheme.rounded(this, Color.TRANSPARENT, if (on) accent else 0x2EFFFFFF, 16f)
    }

    private fun renderPlayPause() {
        if (!::playPause.isInitialized) return
        val playing = player?.let { it.playWhenReady && it.playbackState != Player.STATE_ENDED } == true
        playPause.setImageResource(if (playing) R.drawable.ic_lecteur_pause else R.drawable.ic_lecteur_play)
        playPause.contentDescription = getString(if (playing) R.string.lecteur_pause else R.string.lecteur_play)
    }

    /** Écran gardé allumé seulement pendant la lecture (ou son chargement). */
    private fun renderKeepScreen() {
        val p = player
        val on = p != null && p.playWhenReady &&
            (p.playbackState == Player.STATE_READY || p.playbackState == Player.STATE_BUFFERING)
        if (on == keepOn) return
        keepOn = on
        if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    /** Horloge et progression ; seulement commandes visibles (aucun travail sinon). */
    private fun updateProgress() {
        if (!::seek.isInitialized) return
        val p = player ?: return
        val duration = p.duration
        val position = p.currentPosition
        if (duration == C.TIME_UNSET || duration <= 0) {
            seek.isEnabled = false
            seek.progress = 0
            seek.secondaryProgress = 0
            timeDur.text = if (p.isCurrentMediaItemLive) getString(R.string.lecteur_live) else "--:--"
        } else {
            seek.isEnabled = p.isCurrentMediaItemSeekable
            if (!userSeeking) seek.progress = (position * SEEK_MAX / duration).toInt().coerceIn(0, SEEK_MAX)
            seek.secondaryProgress = (p.bufferedPosition * SEEK_MAX / duration).toInt().coerceIn(0, SEEK_MAX)
            timeDur.text = FluxRules.formatClock(duration)
        }
        if (!userSeeking) timePos.text = FluxRules.formatClock(position)
    }

    private fun toggleLandscape() {
        landscape = !landscape
        requestedOrientation = if (landscape) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        fullscreenButton.contentDescription = getString(if (landscape) R.string.lecteur_fullscreen_exit else R.string.lecteur_fullscreen)
    }

    // ── Pistes : qualité, sous-titres ──────────────────────────────────

    private fun videoQualities(): List<Quality> {
        val p = player ?: return emptyList()
        val out = ArrayList<Quality>()
        for (g in p.currentTracks.groups) {
            if (g.type != C.TRACK_TYPE_VIDEO) continue
            for (i in 0 until g.length) {
                if (!g.isTrackSupported(i)) continue
                val h = g.getTrackFormat(i).height
                if (h > 0) out.add(Quality(g, i, h))
            }
        }
        return out.distinctBy { it.height }.sortedByDescending { it.height }
    }

    private fun textGroups(): List<Tracks.Group> {
        val p = player ?: return emptyList()
        return p.currentTracks.groups.filter { it.type == C.TRACK_TYPE_TEXT && it.isSupported }
    }

    private fun renderTrackChips() {
        if (!::qualityChip.isInitialized) return
        val qualities = videoQualities()
        qualityChip.visibility = if (qualities.size > 1) View.VISIBLE else View.GONE
        qualityChip.text = chosenHeight?.let { FluxRules.formatQuality(it) } ?: getString(R.string.lecteur_quality_auto)
        chipOn(qualityChip, chosenHeight != null)
        val texts = textGroups()
        subChip.visibility = if (texts.isNotEmpty()) View.VISIBLE else View.GONE
        val p = player
        val subsOn = p != null && C.TRACK_TYPE_TEXT !in p.trackSelectionParameters.disabledTrackTypes && texts.any { it.isSelected }
        chipOn(subChip, subsOn)
    }

    private fun pickQuality() {
        val qualities = videoQualities()
        if (qualities.isEmpty()) return
        val menu = NyxMenu(this, qualityChip)
        menu.add(0, R.string.lecteur_quality_auto).checkable(chosenHeight == null)
        for ((i, q) in qualities.withIndex()) {
            menu.add(i + 1, FluxRules.formatQuality(q.height)).checkable(chosenHeight == q.height)
        }
        menu.setOnItemClickListener { item ->
            val p = player ?: return@setOnItemClickListener
            val builder = p.trackSelectionParameters.buildUpon()
            if (item.id == 0) {
                chosenHeight = null
                builder.clearOverridesOfType(C.TRACK_TYPE_VIDEO)
            } else {
                val q = qualities.getOrNull(item.id - 1) ?: return@setOnItemClickListener
                chosenHeight = q.height
                builder.setOverrideForType(TrackSelectionOverride(q.group.mediaTrackGroup, q.index))
            }
            p.trackSelectionParameters = builder.build()
            renderTrackChips()
            scheduleHide()
        }
        handler.removeCallbacks(hideControls)
        menu.show()
    }

    private fun pickSubtitles() {
        val groups = textGroups()
        if (groups.isEmpty()) return
        val p0 = player ?: return
        val disabled = C.TRACK_TYPE_TEXT in p0.trackSelectionParameters.disabledTrackTypes
        val menu = NyxMenu(this, subChip)
        menu.add(0, R.string.lecteur_subtitles_off).checkable(disabled || groups.none { it.isSelected })
        for ((i, g) in groups.withIndex()) {
            val f = g.getTrackFormat(0)
            val name = f.label?.takeIf { it.isNotBlank() }
                ?: f.language?.takeIf { it.isNotBlank() && it != C.LANGUAGE_UNDETERMINED }?.let {
                    Locale.forLanguageTag(it).getDisplayLanguage(Locale.FRENCH).replaceFirstChar { c -> c.titlecase(Locale.FRENCH) }
                }
                ?: getString(R.string.lecteur_track_n, i + 1)
            menu.add(i + 1, name).checkable(!disabled && g.isSelected)
        }
        menu.setOnItemClickListener { item ->
            val p = player ?: return@setOnItemClickListener
            val builder = p.trackSelectionParameters.buildUpon()
            if (item.id == 0) {
                builder.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
            } else {
                val g = groups.getOrNull(item.id - 1) ?: return@setOnItemClickListener
                builder.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
                builder.setOverrideForType(TrackSelectionOverride(g.mediaTrackGroup, 0))
            }
            p.trackSelectionParameters = builder.build()
            renderTrackChips()
            scheduleHide()
        }
        handler.removeCallbacks(hideControls)
        menu.show()
    }

    companion object {
        private const val EXTRA_URL = "io.nyx.browser.extra.LECTEUR_URL"
        private const val EXTRA_TYPE = "io.nyx.browser.extra.LECTEUR_TYPE"
        private const val EXTRA_REFERER = "io.nyx.browser.extra.LECTEUR_REFERER"
        private const val EXTRA_UA = "io.nyx.browser.extra.LECTEUR_UA"
        private const val EXTRA_TITLE = "io.nyx.browser.extra.LECTEUR_TITRE"
        private const val EXTRA_KEY = LecteurNyx.EXTRA_KEY

        private const val STATE_POSITION = "position"
        private const val STATE_PLAY = "play"
        private const val STATE_SPEED = "speed"

        private const val SEEK_MS = 10_000L
        private const val HIDE_MS = 3_000L
        private const val FADE_MS = 180L
        private const val FEEDBACK_MS = 650L
        private const val TICK_MS = 500L
        private const val SEEK_MAX = 1000

        private const val CONNECT_TIMEOUT_MS = 10_000
        private const val READ_TIMEOUT_MS = 15_000

        // Tampon : démarrage rapide, 40 s d'avance au plus, 32 Mo au plus.
        private const val MIN_BUFFER_MS = 15_000
        private const val MAX_BUFFER_MS = 40_000
        private const val START_BUFFER_MS = 1_500
        private const val REBUFFER_MS = 3_000
        private const val TARGET_BUFFER_BYTES = 32 * 1024 * 1024

        private val SPEEDS = floatArrayOf(1f, 1.25f, 1.5f, 2f, 0.5f, 0.75f)
        private val SPEED_LABELS = arrayOf("1×", "1,25×", "1,5×", "2×", "0,5×", "0,75×")

        /**
         * Lecteur pour [flux] ; [title] de la page, [userAgent] de la WebView.
         * `NO_USER_ACTION` : le navigateur ne passe pas en miniature
         * (onUserLeaveHint) parce que le lecteur s'ouvre.
         */
        fun intent(context: Context, flux: Flux, title: String, userAgent: String): Intent =
            Intent(context, LecteurActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION)
                .putExtra(EXTRA_URL, flux.url)
                .putExtra(EXTRA_TYPE, flux.type.name)
                .putExtra(EXTRA_REFERER, flux.referer)
                .putExtra(EXTRA_UA, userAgent)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_KEY, flux.key)
    }
}
