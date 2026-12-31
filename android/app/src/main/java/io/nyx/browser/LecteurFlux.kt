package io.nyx.browser

import java.net.URI
import java.util.Locale

/*
 * Lecteur Nyx — logique pure, sans Android (testée en JVM, cf.
 * `src/test/.../LecteurFluxTest.kt`) : reconnaître un flux vidéo, garder
 * une liste bornée par onglet, écarter les sous-listes HLS et les petites
 * vidéos de pub, refuser les plateformes à DRM, se souvenir des sites où la
 * pastille a été rangée. L'interface est dans [LecteurNyx] et
 * [LecteurActivity].
 */

/** Formats que le Lecteur Nyx sait lire (Media3 ExoPlayer). */
enum class FluxType(val label: String, val manifest: Boolean) {
    HLS("HLS", true),
    DASH("DASH", true),
    MP4("MP4", false),
    WEBM("WebM", false),
    ;

    companion object {
        /** Type d'après l'extension du chemin (sans requête), `null` sinon. */
        fun fromPath(path: String): FluxType? = when {
            path.endsWith(".m3u8", ignoreCase = true) -> HLS
            path.endsWith(".mpd", ignoreCase = true) -> DASH
            path.endsWith(".mp4", ignoreCase = true) || path.endsWith(".m4v", ignoreCase = true) -> MP4
            path.endsWith(".webm", ignoreCase = true) -> WEBM
            else -> null
        }

        /** Nom reçu dans un intent ([name]) → type, `null` si inconnu. */
        fun byName(name: String?): FluxType? = values().firstOrNull { it.name == name }
    }
}

/**
 * Un flux vu par la page. [key] = hôte + chemin (sans requête) : les
 * requêtes par plages d'un même .mp4 et les jetons renouvelés d'un même
 * manifeste ne font qu'une entrée. [mainFrame] : `true` si la vidéo du
 * document principal le lit (sonde), `null` si on ne sait pas.
 */
data class Flux(
    val url: String,
    val type: FluxType,
    val host: String,
    val path: String,
    /** Page de premier niveau, envoyée en Referer. */
    val referer: String,
    val mainFrame: Boolean? = null,
) {
    val key: String get() = host + path
}

/** Vidéo `<video>` du document principal, lue par la sonde au toucher. */
data class SondeVideo(
    /** `currentSrc` http(s), `""` si `blob:` (MSE) ou absent. */
    val src: String,
    /** Durée en secondes, négative si inconnue (direct, pas encore chargée). */
    val duration: Double,
    val width: Int,
    val height: Int,
    val title: String,
)

/** Entrée de la feuille de choix. */
data class FluxChoix(
    val flux: Flux,
    /** Secondes, `null` si inconnue. */
    val duration: Double?,
    /** Hauteur de l'image (720 → « 720p »), `null` si inconnue. */
    val height: Int?,
    /** Titre propre à la vidéo, `null` : celui de la page. */
    val title: String?,
    /** Faux : « Sur le site » (lien signé expiré, échec déjà constaté). */
    val playable: Boolean,
)

/**
 * Flux vus par un onglet, depuis le dernier document principal. Remplie
 * par les fils réseau (`shouldInterceptRequest`), lue par le fil
 * d'interface : tout passe sous le verrou de l'objet, et chaque opération
 * est bornée ([MAX] entrées, aucune allocation hors de l'ajout).
 */
class FluxList {
    private val items = ArrayList<Flux>(MAX)
    private val failed = HashSet<String>()
    /** Clés écartées (pub d'une régie connue) : pas de nouvelle vérification. */
    private val rejected = HashSet<String>()

    /** Une licence DRM a été demandée par la page : aucun Lecteur Nyx. */
    @Volatile var drm: Boolean = false
        private set

    /** Nouveau document principal : on oublie tout. */
    @Synchronized
    fun reset() {
        items.clear()
        failed.clear()
        rejected.clear()
        drm = false
    }

    /** Déjà gardée ([add]) ou déjà écartée ([reject]) : rien à vérifier. */
    @Synchronized
    fun known(key: String): Boolean = key in rejected || items.any { it.key == key }

    /** Pub reconnue : ignorée jusqu'au prochain document (au plus [MAX] × 4 clés). */
    @Synchronized
    fun reject(key: String) {
        if (rejected.size < MAX * 4) rejected.add(key)
    }

    @Synchronized
    fun isRejected(key: String): Boolean = key in rejected

    /** `true` si l'état visible change (pastille à relire). */
    @Synchronized
    fun markDrm(): Boolean {
        if (drm) return false
        drm = true
        return true
    }

    /** Lecture refusée par le serveur : « Sur le site » pour cette page. */
    @Synchronized
    fun markFailed(key: String) {
        if (failed.size < MAX * 2) failed.add(key)
    }

    @Synchronized
    fun failedKeys(): Set<String> = HashSet(failed)

    @Synchronized
    fun snapshot(): List<Flux> = ArrayList(items)

    /**
     * Ajoute [flux] ; `true` si la liste a changé de façon visible (nouvelle
     * entrée, ou manifeste principal qui remplace ses sous-listes).
     */
    @Synchronized
    fun add(flux: Flux): Boolean {
        // Même fichier (plages d'un .mp4, jeton renouvelé) : adresse la plus
        // récente gardée, à la même place.
        val same = items.indexOfFirst { it.key == flux.key }
        if (same >= 0) {
            items[same] = flux.copy(mainFrame = items[same].mainFrame ?: flux.mainFrame)
            return false
        }
        if (flux.type == FluxType.HLS) {
            for (i in items.indices) {
                val other = items[i]
                if (other.type != FluxType.HLS) continue
                when (FluxRules.hlsRelation(other, flux)) {
                    // Sous-liste (qualité, audio, sous-titres) d'un manifeste connu.
                    FluxRules.Relation.CHILD -> return false
                    // Le manifeste principal arrive après une de ses sous-listes.
                    FluxRules.Relation.PARENT -> {
                        items[i] = flux
                        items.removeAll { it !== flux && it.type == FluxType.HLS && FluxRules.hlsRelation(flux, it) == FluxRules.Relation.CHILD }
                        return true
                    }
                    FluxRules.Relation.NONE -> Unit
                }
            }
        }
        if (items.size >= MAX) {
            // Plein : un .mp4 / .webm (souvent une pub) laisse sa place à un
            // manifeste ; sinon les premiers vus restent.
            val victim = if (flux.type.manifest) items.indexOfFirst { !it.type.manifest } else -1
            if (victim < 0) return false
            items.removeAt(victim)
        }
        items.add(flux)
        return true
    }

    companion object {
        const val MAX = 8
    }
}

/** Règles du Lecteur Nyx (fonctions pures). */
object FluxRules {

    /** Vidéos plus courtes : pubs, aperçus, boucles décoratives. */
    const val MIN_DURATION_S = 30.0

    /** Marge avant l'expiration d'un lien signé (le temps de démarrer). */
    private const val EXPIRY_MARGIN_S = 15L

    enum class Relation { NONE, CHILD, PARENT }

    /**
     * Lien entre deux manifestes HLS du même hôte : [b] sous-liste de [a]
     * (même dossier ou plus bas), ou [b] manifeste principal de [a] (dossier
     * parent). Dossier racine : aucun lien (CDN qui range tout à plat).
     */
    fun hlsRelation(a: Flux, b: Flux): Relation {
        if (a.host != b.host) return Relation.NONE
        val da = dir(a.path)
        val db = dir(b.path)
        if (da == "/" || db == "/") return Relation.NONE
        return when {
            da == db -> if (looksMaster(b.path) && !looksMaster(a.path)) Relation.PARENT else Relation.CHILD
            db.startsWith(da) -> Relation.CHILD
            da.startsWith(db) -> Relation.PARENT
            else -> Relation.NONE
        }
    }

    private fun dir(path: String): String = path.substring(0, path.lastIndexOf('/') + 1).ifEmpty { "/" }

    private fun looksMaster(path: String): Boolean {
        val name = path.substringAfterLast('/').lowercase(Locale.ROOT)
        return "master" in name || "playlist" in name || "manifest" in name
    }

    /**
     * Plateformes à DRM et YouTube : jamais de Lecteur Nyx (ni pastille, ni
     * lecture). Les vidéos de ces sites restent sur leur page.
     */
    val DRM_HOSTS: List<String> = listOf(
        "youtube.com", "youtu.be", "youtube-nocookie.com", "googlevideo.com", "ytimg.com",
        "netflix.com", "nflxvideo.net", "nflximg.net",
        "disneyplus.com", "disney-plus.net", "dssott.com", "bamgrid.com",
        "primevideo.com", "amazonvideo.com", "aiv-cdn.net", "media-amazon.com",
        "canalplus.com", "canal-plus.com", "mycanal.fr",
        "max.com", "hbomax.com", "hbo.com",
        "tv.apple.com", "hulu.com", "paramountplus.com", "peacocktv.com",
        "crunchyroll.com", "dazn.com", "beinsports.com", "molotov.tv", "ocs.fr",
        "tf1.fr", "tf1plus.fr", "6play.fr", "m6.fr", "m6plus.fr", "france.tv", "salto.fr",
        "spotify.com", "deezer.com", "music.apple.com",
    )

    /** Hôte (déjà en minuscules) d'une plateforme de [DRM_HOSTS] ? */
    fun isDrmHost(host: String): Boolean {
        val h = host.lowercase(Locale.ROOT).trimEnd('.')
        return DRM_HOSTS.any { h == it || h.endsWith(".$it") }
    }

    /**
     * Requête de licence DRM (Widevine, PlayReady, FairPlay) : la page lit
     * du contenu protégé, même dans un cadre que la sonde ne voit pas.
     * Vérifications de chaînes seulement (fil réseau, chaque requête).
     */
    fun isDrmRequest(host: String, path: String, method: String?): Boolean {
        val h = host.lowercase(Locale.ROOT)
        if ("widevine" in h || "drmtoday" in h || "playready" in h) return true
        if (!"POST".equals(method, ignoreCase = true)) return false
        val p = path.lowercase(Locale.ROOT)
        return "widevine" in p || "playready" in p || "fairplay" in p ||
            "licen" in h || "/licen" in p || "/drm" in p || "drm." in h
    }

    private val EXPIRY = Regex(
        """(?:^|[?&;~_=])(?:expires|expire|expiry|exp|e|validto|valid_to|token_expires)=(\d{10}|\d{13})(?!\d)""",
        RegexOption.IGNORE_CASE,
    )

    /** Lien signé déjà (ou bientôt) expiré, d'après sa requête ; [nowS] en secondes. */
    fun isExpired(url: String, nowS: Long): Boolean {
        val q = url.substringAfter('?', "")
        if (q.isEmpty()) return false
        val m = EXPIRY.find(q) ?: return false
        val raw = m.groupValues[1].toLongOrNull() ?: return false
        val seconds = if (m.groupValues[1].length == 13) raw / 1000 else raw
        return seconds < nowS + EXPIRY_MARGIN_S
    }

    /** Hôte + chemin d'une adresse http(s), `null` sinon (clé de [Flux]). */
    fun keyOf(url: String): String? {
        if (!(url.startsWith("https://", true) || url.startsWith("http://", true))) return null
        return try {
            val u = URI(url)
            val host = u.host?.lowercase(Locale.ROOT) ?: return null
            host + (u.path ?: "")
        } catch (e: java.net.URISyntaxException) {
            null
        }
    }

    /**
     * Liste montrée : manifestes (HLS principaux, DASH) dans l'ordre vu,
     * puis au plus UNE vidéo .mp4 / .webm — la plus longue connue, sinon la
     * plus grande image, sinon la dernière vue ; jamais sous [MIN_DURATION_S]
     * quand la durée est connue. Les lisibles d'abord.
     *
     * [sonde] : vidéos du document principal (vide avant le toucher).
     * [failed] : clés déjà refusées par le serveur. [nowS] : horloge en s.
     */
    fun select(items: List<Flux>, sonde: List<SondeVideo>, failed: Set<String>, nowS: Long): List<FluxChoix> {
        val byKey = HashMap<String, SondeVideo>()
        for (v in sonde) keyOf(v.src)?.let { byKey[it] = v }
        val manifests = ArrayList<FluxChoix>()
        var best: FluxChoix? = null
        var bestRank = -1.0
        for ((index, flux) in items.withIndex()) {
            val v = byKey[flux.key]
            val duration = v?.duration?.takeIf { it > 0 && !it.isInfinite() && !it.isNaN() }
            val choice = FluxChoix(
                flux = if (v != null) flux.copy(mainFrame = true) else flux,
                duration = duration,
                height = v?.height?.takeIf { it > 0 },
                title = v?.title?.trim()?.takeIf { it.isNotEmpty() },
                playable = flux.key !in failed && !isExpired(flux.url, nowS),
            )
            if (flux.type.manifest) {
                manifests.add(choice)
                continue
            }
            if (duration != null && duration < MIN_DURATION_S) continue
            // Rang : durée (heures) ≫ surface ≫ ordre d'arrivée.
            val area = if (v != null) v.width.toDouble() * v.height else 0.0
            val rank = (duration ?: 0.0) * 1e9 + area + index * 1e-3
            if (rank > bestRank) {
                bestRank = rank
                best = choice
            }
        }
        val all = ArrayList<FluxChoix>(manifests.size + 1)
        all.addAll(manifests)
        best?.let { all.add(it) }
        // Tri stable : lisibles d'abord, ordre conservé sinon.
        return all.sortedBy { if (it.playable) 0 else 1 }
    }

    /** « 1 h 52 », « 2 min 14 », « 45 s ». */
    fun formatDuration(seconds: Double): String {
        val s = seconds.toLong().coerceAtLeast(0)
        return when {
            s >= 3600 -> "${s / 3600} h ${"%02d".format(Locale.ROOT, (s % 3600) / 60)}"
            s >= 60 -> "${s / 60} min ${"%02d".format(Locale.ROOT, s % 60)}"
            else -> "$s s"
        }
    }

    /** Horloge du lecteur : « 42:17 », « 1:52:03 ». */
    fun formatClock(ms: Long): String {
        val s = (ms / 1000).coerceAtLeast(0)
        val h = s / 3600
        val m = (s % 3600) / 60
        val sec = s % 60
        return if (h > 0) "%d:%02d:%02d".format(Locale.ROOT, h, m, sec) else "%d:%02d".format(Locale.ROOT, m, sec)
    }

    /** « 1080p » d'après la hauteur de l'image. */
    fun formatQuality(height: Int): String = "${height}p"
}

/**
 * Sites où la pastille a été rangée d'un glissement : hôtes (sans `www.`)
 * du plus ancien au plus récent, [MAX] au plus — le plus ancien sort.
 * Encodés une ligne par hôte (préférences).
 */
object SitesMasques {
    const val MAX = 200

    fun normalize(host: String): String =
        host.trim().lowercase(Locale.ROOT).trimEnd('.').removePrefix("www.")

    fun decode(raw: String?): List<String> =
        raw.orEmpty().split('\n').map { normalize(it) }.filter { it.isNotEmpty() }.distinct().takeLast(MAX)

    fun encode(hosts: List<String>): String = hosts.joinToString("\n")

    fun contains(hosts: List<String>, host: String): Boolean = normalize(host).let { h -> h.isNotEmpty() && h in hosts }

    fun add(hosts: List<String>, host: String): List<String> {
        val h = normalize(host)
        if (h.isEmpty()) return hosts
        return (hosts.filter { it != h } + h).takeLast(MAX)
    }

    fun remove(hosts: List<String>, host: String): List<String> {
        val h = normalize(host)
        return hosts.filter { it != h }
    }
}
