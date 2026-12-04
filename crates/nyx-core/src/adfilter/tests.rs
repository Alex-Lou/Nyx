use super::*;

fn small() -> AdFilter {
    AdFilter::from_lists([
        "||doubleclick.net^\n/pagead/ads?\n||tracker.example^$third-party",
        "||pixel.example^$image",
    ])
}

/// Jeu de règles représentatif (popup, document, cosmétique, scriptlets,
/// redirections, malveillance).
fn rich() -> AdFilter {
    let ads = "\
||popads.example^$popup
||popboth.example^$script,popup
@@||popads.example/allowed^$popup
||adserver.example^
||docblock.example^$document
||ads.example/gpt.js$script,redirect=googletagservices_gpt.js
##.ad-slot
###top-banner
##div[data-ad-unit]
stream.example##.overlay-ad
stream.example##.player-ad:has-text(Publicité)
stream.example##.dim:style(opacity: 0.1 !important)
stream.example##+js(aopr, popunder)
stream.example##+js(nowoif)
stream.example##+js(trusted-set-cookie, a, b)
stream.example#@#.ad-slot
@@||clean.example^$generichide
!#if env_firefox
firefox.example##.only-firefox
!#endif
";
    let malware = "||evil.example^\n";
    AdFilter::from_sources(&[
        ListSource { text: ads, kind: ListKind::Ads },
        ListSource { text: malware, kind: ListKind::Malware },
        ListSource { text: "||phish.example^\n||evil.example^\n", kind: ListKind::Phishing },
    ])
}

#[test]
fn engine_is_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AdFilter>();
}

#[test]
fn blocks_listed() {
    let f = small();
    assert!(f.should_block("https://ad.doubleclick.net/x.js", "https://news.example/", "script"));
    assert!(f.should_block("https://a.example/pagead/ads?c=1", "", "script"));
    assert!(!f.should_block("https://notdoubleclick.net/", "", "document"));
    assert!(!f.should_block("https://example.com/?ref=doubleclick.net", "", "document"));
}

#[test]
fn third_party_and_type_options() {
    let f = small();
    assert!(f.should_block("https://tracker.example/t.js", "https://site.example/", "script"));
    assert!(!f.should_block("https://tracker.example/t.js", "https://tracker.example/", "script"));
    assert!(f.should_block("https://pixel.example/p.gif", "https://site.example/", "image"));
    assert!(!f.should_block("https://pixel.example/p.js", "https://site.example/", "script"));
}

#[test]
fn garbage_never_panics() {
    let f = AdFilter::from_gz_lists([b"not gzip".as_slice(), &[]]);
    assert!(!f.should_block("https://doubleclick.net/", "", "script"));
    assert!(!f.should_block("not a url", "also not", "???"));
    assert!(!f.check_popup("::", ""));
    assert_eq!(f.check_navigation("", "", false), Verdict::Allow);
    assert!(f.cosmetic("nyx://x").css.is_empty());
    assert!(AdFilter::deserialize(b"NYXGUARD\x02\xff\xff").is_none());
    assert!(AdFilter::deserialize(&[]).is_none());
}

#[test]
fn popups() {
    let f = rich();
    let opener = "https://stream.example/watch";
    assert!(f.check_popup("https://popads.example/go?id=1", opener));
    assert!(f.check_popup("https://www.popboth.example/x", opener));
    // `$popup` + type : la règle vaut AUSSI pour les sous-ressources.
    assert!(f.should_block("https://popboth.example/x.js", opener, "script"));
    // Exception `@@…$popup`.
    assert!(!f.check_popup("https://popads.example/allowed/x", opener));
    // Domaine publicitaire entier (règle sans option) : refusé en popup.
    assert!(f.check_popup("https://adserver.example/landing", opener));
    assert!(!f.check_popup("https://docs.example/manual", opener));
    // Avant le moteur : un `$popup` n'affecte pas les requêtes normales.
    assert!(!f.should_block("https://popads.example/img.png", opener, "image"));
}

#[test]
fn navigations() {
    let f = rich();
    let page = "https://stream.example/watch";
    // Redirection sans geste vers un domaine publicitaire : bloquée.
    assert_eq!(f.check_navigation("https://adserver.example/r?x", page, false), Verdict::Ads);
    // Même avec un geste (toucher détourné par le lecteur) : bloquée.
    assert_eq!(f.check_navigation("https://adserver.example/r?x", page, true), Verdict::Ads);
    // `$document` et `$popup` valent aussi avec geste.
    assert_eq!(f.check_navigation("https://docblock.example/", page, true), Verdict::Ads);
    assert_eq!(f.check_navigation("https://popads.example/", page, true), Verdict::Ads);
    // Même site : jamais (sauf malveillance).
    assert_eq!(f.check_navigation("https://cdn.adserver.example/", "https://adserver.example/", false), Verdict::Allow);
    assert_eq!(f.check_navigation("https://stream.example/next", page, false), Verdict::Allow);
    // Malveillance : toujours, même tapée.
    assert_eq!(f.check_navigation("https://evil.example/", page, true), Verdict::Malware);
    assert_eq!(f.check_typed("https://www.evil.example/login"), Verdict::Malware);
    assert_eq!(f.check_typed("https://adserver.example/"), Verdict::Allow);
    // Hameçonnage : verdict distinct ; la malveillance passe devant.
    assert_eq!(f.check_typed("https://phish.example/login"), Verdict::Phishing);
    assert_eq!(f.check_navigation("https://phish.example/", page, false), Verdict::Phishing);
    assert!(f.check_popup("https://phish.example/", page));
    assert!(Verdict::Phishing.is_dangerous() && !Verdict::Ads.is_dangerous());
    assert_eq!(f.check_typed("https://docblock.example/"), Verdict::Allow);
    // Les sous-ressources du domaine malveillant sont bloquées aussi.
    assert!(f.should_block("https://evil.example/x.js", page, "script"));
}

#[test]
fn cosmetic_and_scriptlets() {
    let f = rich();
    let c = f.cosmetic("https://stream.example/watch");
    assert!(c.css.contains(".overlay-ad{display:none!important}"), "{}", c.css);
    assert!(c.css.contains(".dim{opacity: 0.1 !important}"), "{}", c.css);
    // Générique « complexe » (pas une simple classe/id) : livré d'office.
    assert!(c.css.contains("div[data-ad-unit]"), "{}", c.css);
    assert!(!c.generichide);
    assert_eq!(c.procedural.len(), 1);
    assert!(c.procedural[0].contains("has-text"), "{}", c.procedural[0]);
    // Scriptlets : définitions + appels, les « trusted » ignorés.
    assert!(c.scriptlets.contains("function abortOnPropertyRead("), "{}", c.scriptlets);
    assert!(c.scriptlets.contains("abortOnPropertyRead(\"popunder\")"));
    assert!(c.scriptlets.contains("function nyxChain("));
    assert!(c.scriptlets.contains("noWindowOpenIf()"));
    assert!(!c.scriptlets.contains("trusted"));
    // Autre site : ni règles spécifiques ni scriptlets.
    let other = f.cosmetic("https://news.example/");
    assert!(!other.css.contains("overlay-ad"));
    assert!(other.scriptlets.is_empty());
    // `!#if env_firefox` : bloc écarté.
    assert!(!f.cosmetic("https://firefox.example/").css.contains("only-firefox"));
}

#[test]
fn generic_hide() {
    let f = rich();
    let news = f.cosmetic("https://news.example/");
    let css = f.hidden_selectors(&["ad-slot".into(), "content".into()], &["top-banner".into()], &news.exceptions);
    assert!(css.contains(".ad-slot{display:none!important}"), "{css}");
    assert!(css.contains("#top-banner{"), "{css}");
    assert!(!css.contains("content"));
    // Exception `#@#` propre au site.
    let stream = f.cosmetic("https://stream.example/");
    let css = f.hidden_selectors(&["ad-slot".into()], &[], &stream.exceptions);
    assert!(!css.contains("ad-slot"), "{css}");
    // `$generichide`.
    assert!(f.cosmetic("https://clean.example/").generichide);
}

#[test]
fn redirects_and_decisions() {
    let f = rich();
    match f.check("https://ads.example/gpt.js", "https://news.example/", "script") {
        Decision::Redirect(d) => assert!(d.starts_with("data:application/javascript;base64,"), "{d}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(f.check("https://adserver.example/a.js", "https://news.example/", "script"), Decision::Block);
    assert_eq!(f.check("https://news.example/a.js", "https://news.example/", "script"), Decision::Allow);
}

/// Ressources réclamées par les listes uBO / AdGuard des sites de
/// streaming : présentes, donc exécutées (un `+js` inconnu serait ignoré).
#[test]
fn list_resources_available() {
    let f = AdFilter::from_lists(["\
tube.example##+js(m3u-prune, /ad-segment/, .m3u8)
tube.example##+js(xml-prune, xpath(//Period[@id=\"ad\"]), Period, .mpd)
tube.example##+js(json-prune-fetch-response, adPlacements, , propsToMatch, url:/player)
tube.example##+js(json-prune-xhr-response, playerAds)
tube.example##+js(spoof-css, .adsbox, display, block)
tube.example##+js(adjust-setTimeout, countdown, 1000, 0.02)
tube.example##+js(prevent-innerHTML, #player, /vast/)
tube.example##+js(prevent-navigation, /casino/)
tube.example##+js(window.name-defuser)
tube.example##+js(prevent-dialog)
||imasdk.googleapis.com/js/sdkloader/ima3.js$script,redirect=google-ima.js
||vast.example^$xmlhttprequest,redirect=noop-vast4.xml
||media.example/pre.mp4$media,redirect=noop-1s.mp4
"]);
    let s = f.cosmetic("https://tube.example/watch").scriptlets;
    for name in [
        "function m3uPrune(", "function xmlPrune(", "function jsonPruneFetchResponse(", "function jsonPruneXhrResponse(",
        "function nyxJsonRewrite(", "function nyxRewrite(", "function nyxPruner(", "function spoofCss(",
        "function nanoSetTimeoutBooster(", "function preventInnerHTML(", "function preventNavigation(",
        "function windowNameDefuser(", "function preventDialog(", "function nyxOnDom(",
    ] {
        assert!(s.contains(name), "{name} absent");
    }
    let page = "https://tube.example/";
    let data = |url: &str, ty: &str| match f.check(url, page, ty) {
        Decision::Redirect(d) => d,
        other => panic!("{url} : {other:?}"),
    };
    assert!(data("https://imasdk.googleapis.com/js/sdkloader/ima3.js", "script").starts_with("data:application/javascript;base64,"));
    assert!(data("https://vast.example/v", "xmlhttprequest").starts_with("data:text/xml;base64,"));
    assert!(data("https://media.example/pre.mp4", "media").starts_with("data:video/mp4;base64,"));
}

#[test]
fn serialize_roundtrip() {
    let f = rich();
    let bytes = f.serialize();
    let g = AdFilter::deserialize(&bytes).expect("relu");
    assert!(g.check_popup("https://popads.example/x", "https://stream.example/"));
    assert_eq!(g.check_typed("https://evil.example/"), Verdict::Malware);
    assert_eq!(g.check_typed("https://phish.example/"), Verdict::Phishing);
    assert!(g.should_block("https://adserver.example/a.js", "https://news.example/", "script"));
    let c = g.cosmetic("https://stream.example/");
    assert!(c.scriptlets.contains("abortOnPropertyRead(\"popunder\")"));
    assert!(c.css.contains("overlay-ad"));
    // Tronqué / altéré : refusé proprement.
    assert!(AdFilter::deserialize(&bytes[..bytes.len() - 1]).is_none());
}

#[test]
fn css_injection_refused() {
    let mut css = String::new();
    push_rule(&mut css, "a}body{background:red", "display:none!important");
    push_rule(&mut css, ".x", "background:url(https://t.example/p)");
    push_rule(&mut css, ".ok", "display:none!important");
    assert_eq!(css, ".ok{display:none!important}\n");
}

#[test]
fn infer_types() {
    assert_eq!(infer_resource_type("https://x/a.js?v=1", "*/*"), "script");
    assert_eq!(infer_resource_type("https://x/a", "image/webp,*/*"), "image");
    assert_eq!(infer_resource_type("https://x/a", "text/css,*/*;q=0.1"), "stylesheet");
    assert_eq!(infer_resource_type("https://x/frame", "text/html,application/xhtml+xml"), "subdocument");
    assert_eq!(infer_resource_type("https://x/F.WOFF2", ""), "font");
    assert_eq!(infer_resource_type("https://x/api", "application/json"), "xmlhttprequest");
    assert_eq!(infer_resource_type("https://x.com/", ""), "other");
    assert_eq!(infer_resource_type("", ""), "other");
    // Sec-Fetch-Dest prime sur tout le reste.
    assert_eq!(infer_resource_type_full("https://x/a.png", "image/*", "script"), "script");
    assert_eq!(infer_resource_type_full("https://x/f", "*/*", "iframe"), "subdocument");
    assert_eq!(infer_resource_type_full("https://x/f", "*/*", "empty"), "xmlhttprequest");
    assert_eq!(infer_resource_type_full("https://x/v", "*/*", "video"), "media");
    assert_eq!(infer_resource_type_full("https://x/a.js", "*/*", "bogus"), "script");
}

#[test]
fn roots() {
    assert_eq!(root_of("https://a.b/c?d").as_deref(), Some("https://a.b/"));
    assert_eq!(root_of("http://u:p@a.b:8080/").as_deref(), Some("http://a.b:8080/"));
    assert_eq!(root_of("data:x"), None);
    assert_eq!(root_of("https://"), None);
}

#[test]
fn redirect_parts_decode() {
    let f = rich();
    let Decision::Redirect(data) = f.check("https://ads.example/gpt.js", "https://news.example/", "script") else {
        panic!("substitut attendu");
    };
    let (mime, body) = redirect_parts(&data).expect("data:");
    assert_eq!(mime, "application/javascript");
    assert!(!body.is_empty());
    assert_eq!(redirect_parts("data:image/gif;base64,R0lG"), Some(("image/gif", b"GIF".to_vec())));
    assert_eq!(redirect_parts("data:;base64,"), Some(("application/octet-stream", Vec::new())));
    assert_eq!(redirect_parts("data:text/plain,abc"), None);
    assert_eq!(redirect_parts("https://x/"), None);
}

#[test]
fn nyx_rules_hide_duckduckgo_browser_promo() {
    // Règles Nyx toujours chargées, même sans aucune liste.
    let f = AdFilter::from_lists(std::iter::empty::<&str>());
    let c = f.cosmetic("https://duckduckgo.com/?q=rust");
    assert!(c.css.contains(".js-atb-banner"), "{}", c.css);
    assert!(!c.procedural.is_empty(), "filtre :has-text de la promo attendu");
    // Ailleurs : rien.
    assert!(!f.cosmetic("https://example.org/").css.contains("atb-banner"));
}
