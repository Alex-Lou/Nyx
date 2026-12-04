//! Ressources `adblock` embarquées : scriptlets (`##+js(…)`) et petites
//! réponses de substitution (`$redirect=…`).
//!
//! Les scriptlets sont des implémentations originales (`scriptlets.js`),
//! compatibles avec les noms et alias des listes uBlock Origin ; aucune
//! ressource n'est téléchargée — un `+js(…)` inconnu est simplement ignoré
//! par le moteur, un `$redirect` sans ressource devient un blocage simple.

use adblock::resources::{MimeType, Resource, ResourceType};

const SCRIPTLETS: &str = include_str!("scriptlets.js");

/// Toutes les ressources NyxGuard (scriptlets + redirections).
pub fn all() -> Vec<Resource> {
    let mut out = scriptlets();
    out.extend(redirects());
    out
}

/// Découpe `scriptlets.js` en ressources (cf. l'en-tête du fichier).
pub fn scriptlets() -> Vec<Resource> {
    let mut out = Vec::new();
    let mut blocks = SCRIPTLETS.split("\n/// ");
    blocks.next(); // en-tête de licence / commentaires
    for block in blocks {
        let (head, body) = block.split_once('\n').unwrap_or((block, ""));
        let mut words = head.split_whitespace();
        let Some(name) = words.next() else { continue };
        let mut aliases = Vec::new();
        let mut deps = Vec::new();
        for w in words {
            match w.strip_prefix("deps=") {
                Some(d) => deps.extend(d.split(',').filter(|s| !s.is_empty()).map(str::to_owned)),
                None => aliases.push(w.to_owned()),
            }
        }
        let kind = if name.ends_with(".fn") { MimeType::FnJavascript } else { MimeType::ApplicationJavascript };
        out.push(Resource {
            name: name.to_owned(),
            aliases,
            kind: ResourceType::Mime(kind),
            content: base64(body.trim().as_bytes()),
            dependencies: deps,
            permission: Default::default(),
        });
    }
    out
}

/// GIF 1×1 transparent.
const GIF_1X1: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0xff, 0xff, 0x21, 0xf9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
];

/// Substituts neutres : la page croit que le script publicitaire a chargé,
/// sans que rien ne s'affiche ni ne parte sur le réseau.
const ADSBYGOOGLE: &str = "(function(){var a=window.adsbygoogle;var q={loaded:true,push:function(){}};\
try{if(a&&a.length){}}catch(e){}window.adsbygoogle=q;})();";
const ANALYTICS: &str = "(function(){var n=function(){};var ga=function(){var a=arguments[arguments.length-1];\
if(a&&typeof a.hitCallback==='function'){try{a.hitCallback()}catch(e){}}};ga.create=function(){return{get:n,set:n,send:n}};\
ga.getByName=function(){return null};ga.getAll=function(){return[]};ga.remove=n;ga.loaded=true;\
window[window.GoogleAnalyticsObject||'ga']=ga;})();";
const GPT: &str = "(function(){var n=function(){};var slot={addService:function(){return slot},setTargeting:function(){return slot},\
defineSizeMapping:function(){return slot},setCollapseEmptyDiv:function(){return slot},getSlotElementId:function(){return''}};\
var svc={addEventListener:n,enableSingleRequest:n,setTargeting:function(){return svc},collapseEmptyDivs:n,disableInitialLoad:n,\
refresh:n,clear:n,enableLazyLoad:n,setPrivacySettings:n,getSlots:function(){return[]},removeEventListener:n,set:function(){return svc}};\
var g=window.googletag||{};var cmd=g.cmd||[];g.apiReady=true;g.pubadsReady=true;g.pubads=function(){return svc};\
g.defineSlot=function(){return slot};g.defineOutOfPageSlot=function(){return slot};g.enableServices=n;g.display=n;\
g.destroySlots=n;g.companionAds=function(){return svc};g.content=function(){return svc};g.sizeMapping=function(){\
var b={addSize:function(){return b},build:function(){return[]}};return b};\
g.cmd={push:function(f){try{f()}catch(e){}return 1}};window.googletag=g;for(var i=0;i<cmd.length;i++){try{cmd[i]()}catch(e){}}})();";

/// Réponses VAST / VMAP vides : le lecteur conclut « aucune pub » et lance
/// la vidéo, au lieu d'attendre une régie bloquée (écran noir, erreur).
const VAST2: &str = r#"<?xml version="1.0" encoding="UTF-8"?><VAST version="2.0"></VAST>"#;
const VAST3: &str = r#"<?xml version="1.0" encoding="UTF-8"?><VAST version="3.0"></VAST>"#;
const VAST4: &str = r#"<?xml version="1.0" encoding="UTF-8"?><VAST version="4.0" xmlns="http://www.iab.com/VAST"></VAST>"#;
const VMAP1: &str = r#"<?xml version="1.0" encoding="UTF-8"?><vmap:VMAP xmlns:vmap="http://www.iab.net/videosuite/vmap" version="1.0"></vmap:VMAP>"#;

/// Substitut du SDK Google IMA (`ima3.js`) : chaque demande échoue aussitôt.
const GOOGLE_IMA: &str = include_str!("redirects/google-ima.js");
/// Amazon Publisher Services (enchères d'en-tête) : aucune enchère.
const APSTAG: &str = "(function(){var n=function(){};var a={_Q:[],init:n,setDisplayBids:n,targetingKeys:function(){return[]},\
renderImp:n,dpa:n,rpa:n,upa:n,fetchBids:function(o,cb){if(typeof cb==='function'){setTimeout(function(){try{cb([])}catch(e){}},1)}}};\
window.apstag=a;})();";
const AMAZON_ADS: &str = "(function(){var n=function(){};window.amznads={appendScriptTag:n,appendTargetingToAdServerUrl:n,\
appendTargetingToQueryString:n,clearTargetingFromGPTAsync:n,doAllTasks:n,doGetAdsAsync:n,doTask:n,detectIframeAndGetURL:n,\
getAds:n,getAdsAsync:n,getAdForSlot:n,getAdsCallback:n,getDisplayAds:n,getDisplayAdsAsync:n,getDisplayAdsCallback:n,\
getKeys:n,getReferrerURL:n,getScriptSource:n,getTargeting:n,getTokens:n,getValidMilliseconds:n,getVideoAds:n,\
getVideoAdsAsync:n,getVideoAdsCallback:n,handleCallBack:n,hasAds:n,renderAd:n,saveAds:n,setTargeting:n,\
setTargetingForGPTAsync:n,setTargetingForGPTSync:n,tryGetAdsAsync:n,updateAds:n};window.amzn_ads=n;\
window.aax_getad_mpb=n;window.aax_write=n;window.aax_render_ad=n;})();";
const AD_STATUS: &str = "window.google_ad_status=1;";
const COMSCORE: &str = "(function(){var n=function(){};window.COMSCORE={beacon:n,purge:function(){return[]}};})();";
const PREBID_ADS: &str = "(function(){try{window.canRunAds=true;window.isAdBlockActive=false;}catch(e){}})();";
const GA_LEGACY: &str = "(function(){var n=function(){};var t={_trackPageview:n,_trackEvent:n,_setAccount:n,_setDomainName:n,\
_setAllowLinker:n,_getLinkerUrl:function(u){return u},_link:function(u){location.href=u},_setCustomVar:n,_addTrans:n,\
_addItem:n,_trackTrans:n,_initData:n,_setCampaignTrack:n,_setSiteSpeedSampleRate:n};\
window._gat={_getTracker:function(){return t},_createTracker:function(){return t},_getTrackerByName:function(){return t},\
_anonymizeIp:n,_forceSSL:n};var q=window._gaq;window._gaq={push:function(c){if(typeof c==='function'){try{c()}catch(e){}}return 1}};\
if(Array.isArray(q)){for(var i=0;i<q.length;i++){window._gaq.push(q[i])}}})();";

fn redirects() -> Vec<Resource> {
    let r = |name: &str, aliases: &[&str], mime: &str, data: &[u8]| Resource {
        name: name.to_owned(),
        aliases: aliases.iter().map(|s| (*s).to_owned()).collect(),
        kind: ResourceType::Mime(MimeType::from(mime)),
        content: base64(data),
        dependencies: Vec::new(),
        permission: Default::default(),
    };
    vec![
        r("noop.js", &["noopjs"], "application/javascript", b"(function(){})();"),
        r("noop.txt", &["nooptext"], "text/plain", b""),
        r("empty", &[], "text/plain", b""),
        r("noop.html", &["noopframe"], "text/html", b"<!DOCTYPE html>"),
        r("noop.css", &["noopcss"], "text/css", b""),
        r("noop.json", &["noopjson"], "application/json", b"{}"),
        r("1x1.gif", &["1x1-transparent.gif"], "image/gif", GIF_1X1),
        r("googlesyndication_adsbygoogle.js", &["googlesyndication.com/adsbygoogle.js"], "application/javascript", ADSBYGOOGLE.as_bytes()),
        r("google-analytics_analytics.js", &["google-analytics.com/analytics.js", "googletagmanager_gtm.js", "googletagmanager.com/gtm.js"], "application/javascript", ANALYTICS.as_bytes()),
        r("googletagservices_gpt.js", &["googletagservices.com/gpt.js"], "application/javascript", GPT.as_bytes()),
        r("google-analytics_ga.js", &["google-analytics.com/ga.js"], "application/javascript", GA_LEGACY.as_bytes()),
        r("google-ima.js", &["google-ima3", "ima3.js"], "application/javascript", GOOGLE_IMA.as_bytes()),
        r("amazon_apstag.js", &["amazon-apstag"], "application/javascript", APSTAG.as_bytes()),
        r("amazon_ads.js", &["amazon-adsystem.com/aax2/amzn_ads.js"], "application/javascript", AMAZON_ADS.as_bytes()),
        r("doubleclick_instream_ad_status.js", &["doubleclick.net/instream/ad_status.js"], "application/javascript", AD_STATUS.as_bytes()),
        r("scorecardresearch_beacon.js", &["scorecardresearch.com/beacon.js"], "application/javascript", COMSCORE.as_bytes()),
        r("prebid-ads.js", &[], "application/javascript", PREBID_ADS.as_bytes()),
        r("noop-vast2.xml", &["noopvast-2.0"], "text/xml", VAST2.as_bytes()),
        r("noop-vast3.xml", &["noopvast-3.0"], "text/xml", VAST3.as_bytes()),
        r("noop-vast4.xml", &["noopvast-4.0"], "text/xml", VAST4.as_bytes()),
        r("noop-vmap1.xml", &["noop-vmap1.0.xml", "noopvmap-1.0"], "text/xml", VMAP1.as_bytes()),
        r("noop-0.1s.mp3", &["noopmp3-0.1s", "abp-resource:blank-mp3"], "audio/mp3", include_bytes!("redirects/noop-0.1s.mp3")),
        r("noop-1s.mp4", &["noopmp4-1s"], "video/mp4", include_bytes!("redirects/noop-1s.mp4")),
        r("2x2.png", &["2x2-transparent.png"], "image/png", include_bytes!("redirects/2x2.png")),
        r("3x2.png", &["3x2-transparent.png"], "image/png", include_bytes!("redirects/3x2.png")),
        r("32x32.png", &["32x32-transparent.png"], "image/png", include_bytes!("redirects/32x32.png")),
    ]
}

/// Base64 standard (avec `=`), suffisant pour des ressources de quelques Ko.
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Inverse de [`base64`] (alphabet standard, `=` final facultatif) ;
/// `None` sur tout caractère étranger.
pub(super) fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let bytes = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        if chunk.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= digit(c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        for data in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar", &[0, 255, 128, 7]] {
            assert_eq!(base64_decode(&base64(data)).as_deref(), Some(data));
        }
        assert_eq!(base64_decode("Zm9v"), Some(b"foo".to_vec()));
        assert_eq!(base64_decode("Zg"), Some(b"f".to_vec()));
        assert_eq!(base64_decode("Z"), None);
        assert_eq!(base64_decode("Zm9v!"), None);
    }

    #[test]
    fn base64_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn scriptlets_parse() {
        let list = scriptlets();
        assert!(list.len() >= 55, "{} scriptlets", list.len());
        let aopr = list.iter().find(|r| r.name == "abort-on-property-read.js").expect("aopr");
        assert_eq!(aopr.aliases, ["aopr.js"]);
        assert_eq!(aopr.dependencies, ["nyx-chain.fn"]);
        // Toute dépendance citée existe.
        for r in &list {
            for d in &r.dependencies {
                assert!(list.iter().any(|x| &x.name == d), "{} → {d} manquant", r.name);
            }
        }
        // Aucun nom/alias en double (le moteur rejetterait la ressource),
        // redirections comprises.
        let mut seen = std::collections::HashSet::new();
        for r in list.iter().chain(&redirects()) {
            for n in std::iter::once(&r.name).chain(&r.aliases) {
                assert!(seen.insert(n.clone()), "doublon {n}");
            }
        }
    }
}
