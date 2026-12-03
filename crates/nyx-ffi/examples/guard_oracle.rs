//! Oracle NyxGuard pour les tests navigateur (`tests/adblock/run.mjs`) :
//! expose les VRAIES décisions de `nyx_ffi::guard_api` (celles qu'appelle
//! Android) sur stdin/stdout, une requête JSON par ligne.
//!
//! `cargo run -p nyx-ffi --example guard_oracle -- <liste.txt> [badware.txt]`
//!
//! Requêtes : `{"op":"block","url","src","type","top"}`,
//! `{"op":"popup","url","opener"}`, `{"op":"nav","url","from","gesture"}`,
//! `{"op":"cosmetic","frame","top"}`, `{"op":"scriptlets","url"}`,
//! `{"op":"generic","frame","top","msg"}`. Réponse : `{"r": …}`.

use std::io::{BufRead, Write};

use nyx_ffi::guard_api;
use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lists: Vec<Vec<u8>> = args.iter().map(|p| std::fs::read(p).expect("liste")).collect();
    let malware: Vec<bool> = (0..lists.len()).map(|i| i > 0).collect();
    let stats = guard_api::build(&lists, &malware, "");
    eprintln!("oracle prêt : {stats}");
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
            "type" => json!(nyx_ffi::resource_type_full(&s("url"), &s("accept"), &s("dest"))),
            _ => Value::Null,
        };
        if writeln!(out, "{}", json!({ "r": r })).is_err() || out.flush().is_err() {
            break;
        }
    }
}
