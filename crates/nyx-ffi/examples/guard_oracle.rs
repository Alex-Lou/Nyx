//! Oracle NyxGuard pour les tests navigateur (`tests/adblock/run.mjs`) :
//! expose les VRAIES décisions de `nyx_ffi::guard_api` (celles qu'appelle
//! Android) sur stdin/stdout, une requête JSON par ligne.
//!
//! `cargo run -p nyx-ffi --example guard_oracle -- <liste.txt> [badware.txt] [phishing=<liste.txt>]`
//! (listes suivantes : malveillance, ou hameçonnage avec `phishing=`)
//!
//! Requêtes : `{"op":"block","url","src","type","top"}`,
//! `{"op":"popup","url","opener"}`, `{"op":"nav","url","from","gesture"}`,
//! `{"op":"cosmetic","frame","top"}`, `{"op":"scriptlets","url"}`,
//! `{"op":"generic","frame","top","msg"}`, `{"op":"allowed","url","opener","anchor"}`,
//! `{"op":"tabunder","url","from","anchor","popup"}`, `{"op":"dialog","kind","frame","top","shown"}`,
//! `{"op":"ws","url","frame","top"}`, `{"op":"page","frame","top","msg"}`
//! (message du script de page, comme le pont Windows) ; pack « sûreté &
//! défense » : `{"op":"typed","url"}`, `{"op":"alert","url","kind"}`,
//! `{"op":"query","url","kind"}`, `{"op":"text","url","kind"}`,
//! `{"op":"https","url"}`, `{"op":"download","name","mime","url","page","typed"}`,
//! `{"op":"fp"}`, `{"op":"setallow","hosts"}` ; économie de données
//! (`nyx_core::datasaver`, un onglet) : `{"op":"dsnew","on"}`,
//! `{"op":"dsblock","url","image"}`, `{"op":"dsmsg","msg"}`. Réponse : `{"r": …}`.

use std::io::{BufRead, Write};

use nyx_core::adfilter::ListKind;
use nyx_ffi::guard_api;
use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut lists = Vec::new();
    let mut kinds = Vec::new();
    for (i, a) in args.iter().enumerate() {
        let (path, kind) = match a.strip_prefix("phishing=") {
            Some(p) => (p, ListKind::Phishing),
            None if i > 0 => (a.as_str(), ListKind::Malware),
            None => (a.as_str(), ListKind::Ads),
        };
        lists.push(std::fs::read(path).expect("liste"));
        kinds.push(kind);
    }
    let stats = guard_api::build_kinds(&lists, &kinds, "");
    eprintln!("oracle prêt : {stats}");
    let mut saver = nyx_core::datasaver::PageState::default();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(q) = serde_json::from_str::<Value>(&line) else { continue };
        let s = |k: &str| q.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        let r = match s("op").as_str() {
            "block" => json!(guard_api::block_response(&s("url"), &s("src"), &s("type"), &s("top"))),
            "popup" => json!(guard_api::check_popup(&s("url"), &s("opener"))),
            "nav" => json!(guard_api::check_navigation(
                &s("url"),
                &s("from"),
                q.get("gesture").and_then(Value::as_bool).unwrap_or(false)
            )),
            "cosmetic" => json!(guard_api::cosmetic_json(&s("frame"), &s("top"))),
            "scriptlets" => json!(guard_api::scriptlet_script(&s("url"))),
            "generic" => json!(guard_api::generic_css(&s("frame"), &s("top"), &s("msg"))),
            "allowed" => json!(guard_api::popup_allowed(&s("url"), &s("opener"), &s("anchor"))),
            "tabunder" => json!(guard_api::tab_under(&s("url"), &s("from"), &s("anchor"), &s("popup"))),
            "dialog" => json!(guard_api::dialog_allowed(
                &s("kind"),
                &s("frame"),
                &s("top"),
                q.get("shown").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
            )),
            "ws" => json!(guard_api::websocket_blocked(&s("url"), &s("frame"), &s("top"))),
            "page" => {
                let p = guard_api::page_message(&s("frame"), &s("top"), &s("msg"));
                json!({ "reply": p.reply, "blocked": p.blocked, "tap": p.tap })
            }
            "type" => json!(nyx_ffi::resource_type_full(&s("url"), &s("accept"), &s("dest"))),
            "typed" => json!(guard_api::check_typed(&s("url"))),
            "alert" => json!(guard_api::alert_json(&s("url"), &s("kind"))),
            "query" => json!(guard_api::interstitial_query(&s("url"), &s("kind"))),
            "text" => json!(guard_api::alert_text(&s("url"), &s("kind"))),
            "https" => json!(guard_api::https_upgrade(&s("url"))),
            "download" => json!(guard_api::download_alert(&s("name"), &s("mime"), &s("url"), &s("page"), &s("typed"))),
            "fp" => json!(guard_api::fp_script()),
            "dsnew" => {
                saver.new_page(q.get("on").and_then(Value::as_bool).unwrap_or(false));
                Value::Null
            }
            "dsblock" => json!(saver.blocks(&s("url"), q.get("image").and_then(Value::as_bool).unwrap_or(false))),
            "dsmsg" => json!(saver.message(&s("msg"))),
            "setallow" => {
                guard_api::set_allowlist(&s("hosts"));
                Value::Null
            }
            _ => Value::Null,
        };
        if writeln!(out, "{}", json!({ "r": r })).is_err() || out.flush().is_err() {
            break;
        }
    }
}
