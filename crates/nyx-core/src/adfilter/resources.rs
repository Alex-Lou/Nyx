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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(list.len() >= 30, "{} scriptlets", list.len());
        let aopr = list.iter().find(|r| r.name == "abort-on-property-read.js").expect("aopr");
        assert_eq!(aopr.aliases, ["aopr.js"]);
        assert_eq!(aopr.dependencies, ["nyx-chain.fn"]);
        // Toute dépendance citée existe.
        for r in &list {
            for d in &r.dependencies {
                assert!(list.iter().any(|x| &x.name == d), "{} → {d} manquant", r.name);
            }
        }
        // Aucun nom/alias en double (le moteur rejetterait la ressource).
        let mut seen = std::collections::HashSet::new();
        for r in &list {
            for n in std::iter::once(&r.name).chain(&r.aliases) {
                assert!(seen.insert(n.clone()), "doublon {n}");
            }
        }
    }
}
