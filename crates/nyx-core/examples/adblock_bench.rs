//! Mesure NyxGuard sur des listes réelles : temps de construction, taille
//! sérialisée, mémoire résidente (Linux), coût d'une requête et d'un
//! paquet cosmétique.
//!
//! Usage : `cargo run --release -p nyx-core --example adblock_bench -- <dossier>`
//! — `<dossier>` contient des `.txt` (les noms `badware*`/`urlhaus*` sont
//! traités comme listes de malveillance) ; les listes intégrées
//! `assets/filterlists/*.txt.gz` sont toujours ajoutées.

use std::time::Instant;

use nyx_core::adfilter::{gunzip_list, AdFilter, ListKind, ListSource};

fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).map(str::to_owned))
        .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse().ok()))
        .unwrap_or(0)
}

fn main() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/filterlists/");
    let mut texts: Vec<(String, ListKind)> = ["easylist.txt.gz", "easyprivacy.txt.gz"]
        .iter()
        .map(|f| (gunzip_list(&std::fs::read(format!("{root}{f}")).unwrap_or_default()), ListKind::Ads))
        .collect();
    if let Some(dir) = std::env::args().nth(1) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).expect("dossier").flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".txt") {
                continue;
            }
            let kind = if name.starts_with("badware") || name.starts_with("urlhaus") {
                ListKind::Malware
            } else if name.starts_with("phishing") {
                ListKind::Phishing
            } else {
                ListKind::Ads
            };
            texts.push((std::fs::read_to_string(e.path()).unwrap_or_default(), kind));
        }
    }
    let lines: usize = texts.iter().map(|(t, _)| t.lines().count()).sum();
    let bytes: usize = texts.iter().map(|(t, _)| t.len()).sum();
    let sources: Vec<ListSource> = texts.iter().map(|(t, k)| ListSource { text: t, kind: *k }).collect();

    let before = rss_kib();
    let t = Instant::now();
    let f = AdFilter::from_sources(&sources);
    let build = t.elapsed();
    drop(sources);
    drop(texts);
    let after = rss_kib();
    let ser = f.serialize();
    let before_load = rss_kib();
    let t = Instant::now();
    let g = AdFilter::deserialize(&ser).expect("cache relu");
    let load = t.elapsed();
    let loaded = rss_kib().saturating_sub(before_load);

    let t = Instant::now();
    let mut blocked = 0;
    for i in 0..10_000 {
        let url = format!("https://cdn{}.example.com/assets/app{i}.js?v={i}", i % 7);
        blocked += usize::from(g.should_block(&url, "https://news.example/", "script"));
        blocked += usize::from(g.should_block("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", "https://news.example/", "script"));
    }
    let per_req = t.elapsed() / 20_000;
    let t = Instant::now();
    let c = g.cosmetic("https://www.example-stream.com/watch/1");
    let cos = t.elapsed();

    println!("listes : {} lignes, {} Kio de texte", lines, bytes / 1024);
    println!("construction : {:.2?}  (RSS +{} Mio après libération des textes)", build, after.saturating_sub(before) / 1024);
    println!("cache sérialisé : {} Kio, relu en {:.2?} (RSS +{} Mio)", ser.len() / 1024, load, loaded / 1024);
    println!("requête : {:.1?} en moyenne ({} bloquées / 20 000)", per_req, blocked);
    println!(
        "cosmétique (site sans règle propre) : {} Kio de CSS, {} procéduraux, {} o de scriptlets, en {:.2?}",
        c.css.len() / 1024,
        c.procedural.len(),
        c.scriptlets.len(),
        cos
    );
    drop(f);
}
