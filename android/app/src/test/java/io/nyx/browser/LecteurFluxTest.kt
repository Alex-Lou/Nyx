package io.nyx.browser

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Lecteur Nyx : tri et filtrage des flux, sites masqués, liste DRM (JVM seule). */
class LecteurFluxTest {

    private val page = "https://streaming-exemple.net/film/la-nuit"
    private val now = 1_800_000_000L

    private fun flux(url: String): Flux {
        val key = FluxRules.keyOf(url)!!
        val host = key.substringBefore('/')
        val path = "/" + key.substringAfter('/', "")
        return Flux(url, FluxType.fromPath(path)!!, host, path, page)
    }

    @Test
    fun typeDApresLExtension() {
        assertEquals(FluxType.HLS, FluxType.fromPath("/v/master.M3U8"))
        assertEquals(FluxType.DASH, FluxType.fromPath("/v/manifest.mpd"))
        assertEquals(FluxType.MP4, FluxType.fromPath("/v/film.mp4"))
        assertEquals(FluxType.MP4, FluxType.fromPath("/v/film.m4v"))
        assertEquals(FluxType.WEBM, FluxType.fromPath("/v/clip.webm"))
        assertNull(FluxType.fromPath("/v/seg-001.ts"))
        assertNull(FluxType.fromPath("/v/film.mp4.html"))
        assertEquals(FluxType.HLS, FluxType.byName("HLS"))
        assertNull(FluxType.byName("<script>"))
    }

    @Test
    fun manifestePrincipalSansSesSousListes() {
        val list = FluxList()
        assertTrue(list.add(flux("https://cdn.x.net/films/42/master.m3u8?t=1")))
        // Qualités et audio : même dossier ou plus bas → ignorés.
        assertFalse(list.add(flux("https://cdn.x.net/films/42/index_720.m3u8")))
        assertFalse(list.add(flux("https://cdn.x.net/films/42/1080p/index.m3u8")))
        assertFalse(list.add(flux("https://cdn.x.net/films/42/audio/fr.m3u8")))
        // Jeton renouvelé : même entrée, adresse la plus récente.
        assertFalse(list.add(flux("https://cdn.x.net/films/42/master.m3u8?t=2")))
        val all = list.snapshot()
        assertEquals(1, all.size)
        assertEquals("https://cdn.x.net/films/42/master.m3u8?t=2", all[0].url)
        // Autre vidéo (autre dossier) : gardée.
        assertTrue(list.add(flux("https://cdn.x.net/films/43/master.m3u8")))
        assertEquals(2, list.snapshot().size)
    }

    @Test
    fun manifestePrincipalArriveApresSaSousListe() {
        val list = FluxList()
        assertTrue(list.add(flux("https://cdn.x.net/v/9/hd/index.m3u8")))
        assertTrue(list.add(flux("https://cdn.x.net/v/9/master.m3u8")))
        val all = list.snapshot()
        assertEquals(1, all.size)
        assertEquals("/v/9/master.m3u8", all[0].path)
    }

    @Test
    fun dossierRacineSansLien() {
        val list = FluxList()
        assertTrue(list.add(flux("https://cdn.x.net/a.m3u8")))
        assertTrue(list.add(flux("https://cdn.x.net/b.m3u8")))
        assertEquals(2, list.snapshot().size)
    }

    @Test
    fun listeBorneeEtManifestesPrioritaires() {
        val list = FluxList()
        for (i in 1..FluxList.MAX) list.add(flux("https://ads$i.net/clip$i.mp4"))
        assertEquals(FluxList.MAX, list.snapshot().size)
        // Plein de .mp4 : un nouveau .mp4 n'entre pas…
        assertFalse(list.add(flux("https://ads99.net/clip99.mp4")))
        // … un manifeste prend la place du plus ancien .mp4.
        assertTrue(list.add(flux("https://cdn.x.net/v/1/master.m3u8")))
        val all = list.snapshot()
        assertEquals(FluxList.MAX, all.size)
        assertTrue(all.none { it.host == "ads1.net" })
        assertTrue(all.any { it.type == FluxType.HLS })
        list.reset()
        assertTrue(list.snapshot().isEmpty())
    }

    @Test
    fun pubsVerifieesUneFoisParDocument() {
        val list = FluxList()
        val film = flux("https://cdn.x.net/film.mp4")
        assertFalse(list.known(film.key))
        list.add(film)
        assertTrue(list.known(film.key))
        list.reject("pub.net/pre.mp4")
        assertTrue(list.isRejected("pub.net/pre.mp4"))
        assertTrue(list.known("pub.net/pre.mp4"))
        list.markDrm()
        assertTrue(list.drm)
        list.markFailed(film.key)
        assertEquals(setOf(film.key), list.failedKeys())
        list.reset()
        assertFalse(list.known(film.key))
        assertFalse(list.isRejected("pub.net/pre.mp4"))
        assertFalse(list.drm)
        assertTrue(list.failedKeys().isEmpty())
    }

    @Test
    fun petitesVideosEcarteesEtUneSeuleMp4() {
        val pub = flux("https://pub.net/pre.mp4")
        val film = flux("https://cdn.x.net/film.mp4")
        val bande = flux("https://cdn.x.net/bande.mp4")
        val hls = flux("https://cdn.x.net/v/1/master.m3u8")
        val sonde = listOf(
            SondeVideo("https://pub.net/pre.mp4", 15.0, 640, 360, ""),
            SondeVideo("https://cdn.x.net/film.mp4", 6720.0, 1920, 1080, "La Nuit des étoiles"),
            SondeVideo("https://cdn.x.net/bande.mp4", 134.0, 1280, 720, ""),
        )
        val choix = FluxRules.select(listOf(pub, film, hls, bande), sonde, emptySet(), now)
        // Manifestes d'abord, puis la plus longue des .mp4 (la pub de 15 s sort).
        assertEquals(listOf(hls.key, film.key), choix.map { it.flux.key })
        val f = choix[1]
        assertEquals(6720.0, f.duration!!, 0.0)
        assertEquals(1080, f.height)
        assertEquals("La Nuit des étoiles", f.title)
        assertEquals(true, f.flux.mainFrame)
        assertNull(choix[0].flux.mainFrame)
    }

    @Test
    fun sansSondeLaDerniereMp4() {
        val a = flux("https://cdn.x.net/a.mp4")
        val b = flux("https://cdn.x.net/b.webm")
        val choix = FluxRules.select(listOf(a, b), emptyList(), emptySet(), now)
        assertEquals(listOf(b.key), choix.map { it.flux.key })
    }

    @Test
    fun seulementDesPubsCourtes() {
        val a = flux("https://cdn.x.net/a.mp4")
        val choix = FluxRules.select(listOf(a), listOf(SondeVideo(a.url, 12.0, 0, 0, "")), emptySet(), now)
        assertTrue(choix.isEmpty())
    }

    @Test
    fun lienExpireOuRefuseSurLeSite() {
        val expire = flux("https://cdn.x.net/v/1/master.m3u8?expires=${now - 5}&sig=ab")
        val valide = flux("https://cdn.x.net/v/2/master.m3u8?exp=${now + 3600}")
        val refuse = flux("https://cdn.x.net/v/3/master.m3u8")
        val choix = FluxRules.select(listOf(expire, valide, refuse), emptyList(), setOf(refuse.key), now)
        assertEquals(listOf(valide.key, expire.key, refuse.key), choix.map { it.flux.key })
        assertEquals(listOf(true, false, false), choix.map { it.playable })
    }

    @Test
    fun expirationDesLiensSignes() {
        assertTrue(FluxRules.isExpired("https://x/a.m3u8?e=${now - 1}", now))
        assertTrue(FluxRules.isExpired("https://x/a.m3u8?hdnts=exp=${now + 5}~acl=*", now))
        assertTrue(FluxRules.isExpired("https://x/a.m3u8?Expires=${(now - 60) * 1000}", now))
        assertFalse(FluxRules.isExpired("https://x/a.m3u8?expires=${now + 600}", now))
        assertFalse(FluxRules.isExpired("https://x/a.m3u8?id=1700000000", now))
        assertFalse(FluxRules.isExpired("https://x/a.m3u8", now))
    }

    @Test
    fun plateformesDrmEtYoutube() {
        assertTrue(FluxRules.isDrmHost("www.youtube.com"))
        assertTrue(FluxRules.isDrmHost("m.youtube.com"))
        assertTrue(FluxRules.isDrmHost("youtu.be"))
        assertTrue(FluxRules.isDrmHost("rr3---sn-a.googlevideo.com"))
        assertTrue(FluxRules.isDrmHost("www.netflix.com"))
        assertTrue(FluxRules.isDrmHost("www.disneyplus.com"))
        assertTrue(FluxRules.isDrmHost("www.primevideo.com"))
        assertTrue(FluxRules.isDrmHost("www.canalplus.com"))
        assertTrue(FluxRules.isDrmHost("WWW.MYCANAL.FR."))
        assertFalse(FluxRules.isDrmHost("streaming-exemple.net"))
        assertFalse(FluxRules.isDrmHost("notyoutube.com"))
        assertFalse(FluxRules.isDrmHost("youtube.com.evil.net"))
    }

    @Test
    fun requetesDeLicence() {
        assertTrue(FluxRules.isDrmRequest("lic.drmtoday.com", "/license-proxy-widevine/cenc/", "POST"))
        assertTrue(FluxRules.isDrmRequest("widevine-proxy.x.net", "/", "GET"))
        assertTrue(FluxRules.isDrmRequest("api.x.net", "/v1/license", "POST"))
        assertTrue(FluxRules.isDrmRequest("api.x.net", "/drm/wv", "post"))
        assertFalse(FluxRules.isDrmRequest("api.x.net", "/v1/license", "GET"))
        assertFalse(FluxRules.isDrmRequest("api.x.net", "/stats", "POST"))
        assertFalse(FluxRules.isDrmRequest("cdn.x.net", "/v/master.m3u8", "GET"))
    }

    @Test
    fun sitesMasquesBornes() {
        var hosts = SitesMasques.decode(null)
        assertTrue(hosts.isEmpty())
        hosts = SitesMasques.add(hosts, "www.Exemple.net")
        assertTrue(SitesMasques.contains(hosts, "exemple.net"))
        assertTrue(SitesMasques.contains(hosts, "WWW.exemple.net"))
        assertFalse(SitesMasques.contains(hosts, "autre.net"))
        assertFalse(SitesMasques.contains(hosts, ""))
        // Ré-ajout : pas de doublon, passe en dernier.
        hosts = SitesMasques.add(SitesMasques.add(hosts, "b.net"), "exemple.net")
        assertEquals(listOf("b.net", "exemple.net"), hosts)
        // Aller-retour par les préférences.
        assertEquals(hosts, SitesMasques.decode(SitesMasques.encode(hosts)))
        // Bornée : le plus ancien sort.
        for (i in 0 until SitesMasques.MAX) hosts = SitesMasques.add(hosts, "s$i.net")
        assertEquals(SitesMasques.MAX, hosts.size)
        assertFalse(SitesMasques.contains(hosts, "b.net"))
        assertTrue(SitesMasques.contains(hosts, "s${SitesMasques.MAX - 1}.net"))
        hosts = SitesMasques.remove(hosts, "s0.net")
        assertFalse(SitesMasques.contains(hosts, "s0.net"))
    }

    @Test
    fun formats() {
        assertEquals("1 h 52", FluxRules.formatDuration(6723.0))
        assertEquals("2 min 14", FluxRules.formatDuration(134.0))
        assertEquals("45 s", FluxRules.formatDuration(45.4))
        assertEquals("42:17", FluxRules.formatClock(2_537_000))
        assertEquals("1:52:03", FluxRules.formatClock(6_723_000))
        assertEquals("0:00", FluxRules.formatClock(-5))
        assertEquals("1080p", FluxRules.formatQuality(1080))
    }
}
