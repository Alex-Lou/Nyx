//! Console en lecture seule — pur, testé sur l'hôte.
//!
//! Les messages arrivent du protocole DevTools de WebView2 (abonnement natif
//! dans `webview2`, jamais via un script de page) : `Runtime.consoleAPICalled`,
//! `Runtime.exceptionThrown`, `Log.entryAdded`. Ce module les convertit en
//! [`Entry`] bornées, les garde dans un tampon circulaire par onglet et rend
//! la page `nyx://console?tab=<n>` (aucun script, aucune saisie, aucun eval).

use std::collections::VecDeque;

use nyx_core::theme;
use nyx_core::url::{form_encode, html_escape};
use serde_json::Value;

use crate::source::VIEWER_CSS;
use crate::tabs::TabId;

/// Entrées gardées par onglet.
pub const CAPACITY: usize = 500;
/// Longueur max du texte d'une entrée (octets).
pub const MAX_TEXT: usize = 4 * 1024;
/// Rafraîchissement de la page console (secondes).
pub const REFRESH_SECS: u32 = 2;

/// Événements DevTools écoutés.
pub const EVENTS: [&str; 3] = ["Runtime.consoleAPICalled", "Runtime.exceptionThrown", "Log.entryAdded"];
/// Domaines à activer pour les recevoir.
pub const ENABLE: [&str; 2] = ["Runtime.enable", "Log.enable"];

/// CSP de la page console : aucun script, aucune ressource.
pub const CONSOLE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; \
                               form-action 'none'; frame-ancestors 'none'";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Info,
    Debug,
}

impl Level {
    fn from_cdp(s: &str) -> Self {
        match s {
            "error" | "assert" => Self::Error,
            "warning" | "warn" => Self::Warning,
            "debug" | "verbose" | "trace" => Self::Debug,
            _ => Self::Info,
        }
    }

    fn class(self) -> &'static str {
        match self {
            Self::Error => "err",
            Self::Warning => "warn",
            Self::Info => "info",
            Self::Debug => "dbg",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub level: Level,
    pub text: String,
    /// `url:ligne` (vide si inconnu).
    pub source: String,
    /// Heure locale `HH:MM:SS`.
    pub time: String,
}

/// Filtre de la page console.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Errors,
    Warnings,
    Infos,
}

impl Filter {
    pub const ALL: [(Filter, &'static str, &'static str); 4] = [
        (Filter::All, "all", "Tout"),
        (Filter::Errors, "errors", "Erreurs"),
        (Filter::Warnings, "warnings", "Avertissements"),
        (Filter::Infos, "infos", "Infos"),
    ];

    pub fn parse(s: &str) -> Self {
        Self::ALL.iter().find(|(_, id, _)| *id == s).map_or(Self::All, |(f, _, _)| *f)
    }

    fn id(self) -> &'static str {
        Self::ALL.iter().find(|(f, _, _)| *f == self).map_or("all", |(_, id, _)| id)
    }

    pub fn keeps(self, level: Level) -> bool {
        match self {
            Self::All => true,
            Self::Errors => level == Level::Error,
            Self::Warnings => level == Level::Warning,
            Self::Infos => matches!(level, Level::Info | Level::Debug),
        }
    }
}

/// Tampon circulaire d'un onglet.
#[derive(Debug, Default, Clone)]
pub struct Log {
    entries: VecDeque<Entry>,
    /// Entrées perdues (tampon plein) depuis le dernier effacement.
    pub dropped: usize,
}

impl Log {
    pub fn push(&mut self, entry: Entry) {
        if self.entries.len() == CAPACITY {
            self.entries.pop_front();
            self.dropped += 1;
        }
        self.entries.push_back(entry);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.dropped = 0;
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Entry> + ExactSizeIterator {
        self.entries.iter()
    }
}

/// Événement DevTools (`event` ∈ [`EVENTS`], paramètres JSON) → entrée.
pub fn parse_event(event: &str, json: &str, time: &str) -> Option<Entry> {
    let v: Value = serde_json::from_str(json).ok()?;
    let (level, text, url, line) = match event {
        "Runtime.consoleAPICalled" => {
            let level = Level::from_cdp(v.get("type")?.as_str()?);
            let text = v
                .get("args")
                .and_then(Value::as_array)
                .map(|args| args.iter().map(remote_object).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let frame = v.pointer("/stackTrace/callFrames/0");
            (level, text, frame.and_then(|f| f.get("url")), frame.and_then(|f| f.get("lineNumber")))
        }
        "Runtime.exceptionThrown" => {
            let d = v.get("exceptionDetails")?;
            let text = d
                .pointer("/exception/description")
                .and_then(Value::as_str)
                .or_else(|| d.get("text").and_then(Value::as_str))
                .unwrap_or("Exception")
                .to_string();
            (Level::Error, text, d.get("url"), d.get("lineNumber"))
        }
        "Log.entryAdded" => {
            let e = v.get("entry")?;
            let level = Level::from_cdp(e.get("level").and_then(Value::as_str).unwrap_or("info"));
            let text = e.get("text").and_then(Value::as_str).unwrap_or("").to_string();
            (level, text, e.get("url"), e.get("lineNumber"))
        }
        _ => return None,
    };
    let url = url.and_then(Value::as_str).unwrap_or("");
    let source = match (url, line.and_then(Value::as_u64)) {
        ("", _) => String::new(),
        (u, Some(l)) => format!("{}:{}", clip(u, 512), l + 1), // DevTools : lignes à partir de 0
        (u, None) => clip(u, 512),
    };
    Some(Entry { level, text: clip(&text, MAX_TEXT), source, time: time.to_string() })
}

/// Valeur affichable d'un `Runtime.RemoteObject`.
fn remote_object(o: &Value) -> String {
    if let Some(s) = o.get("value").and_then(Value::as_str) {
        return clip(s, MAX_TEXT);
    }
    if let Some(v) = o.get("value") {
        return clip(&v.to_string(), MAX_TEXT);
    }
    for key in ["unserializableValue", "description", "type"] {
        if let Some(s) = o.get(key).and_then(Value::as_str) {
            return clip(s, MAX_TEXT);
        }
    }
    String::new()
}

/// Tronque à `max` octets (frontière de caractère) avec « … ».
fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…", &s[..cut])
}

/// URL interne de la console d'un onglet.
pub fn url(tab: TabId, filter: Filter) -> String {
    format!("{}console?tab={tab}&level={}", crate::nav::INTERNAL_ORIGIN, filter.id())
}

/// Page console. `log = None` : onglet fermé.
pub fn page_html(tab: TabId, page_url: &str, log: Option<&Log>, filter: Filter) -> String {
    let filters: String = Filter::ALL
        .iter()
        .map(|(f, _, label)| {
            let on = if *f == filter { " on" } else { "" };
            format!("<a class=\"f{on}\" href=\"{}\">{label}</a>", html_escape(&url(tab, *f)))
        })
        .collect();
    let clear = format!(
        "{}console/clear?tab={tab}&level={}",
        crate::nav::INTERNAL_ORIGIN,
        form_encode(filter.id())
    );
    let body = match log {
        None => "<p class=\"none\">Onglet fermé.</p>".to_string(),
        Some(log) => {
            let rows: String = log
                .iter()
                .rev()
                .filter(|e| filter.keeps(e.level))
                .map(|e| {
                    format!(
                        "<li class=\"{}\"><time>{}</time><span class=\"msg\">{}</span><span class=\"src\">{}</span></li>",
                        e.level.class(),
                        html_escape(&e.time),
                        html_escape(&e.text),
                        html_escape(&e.source)
                    )
                })
                .collect();
            let dropped = if log.dropped > 0 {
                format!("<p class=\"none\">{} entrée(s) plus ancienne(s) non conservée(s).</p>", log.dropped)
            } else {
                String::new()
            };
            if rows.is_empty() {
                format!("<p class=\"none\">Aucun message.</p>{dropped}")
            } else {
                format!("<ul>{rows}</ul>{dropped}")
            }
        }
    };
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\">\
<meta http-equiv=\"refresh\" content=\"{REFRESH_SECS}\"><title>Console</title>{tokens}\
<style>{VIEWER_CSS}{CONSOLE_CSS}</style></head><body><header><h1>Console (lecture seule) — {page}</h1>\
<nav>{filters}</nav><a class=\"f\" href=\"{clear}\">Effacer</a></header>{body}</body></html>",
        tokens = theme::ROOT,
        page = html_escape(page_url),
        clear = html_escape(&clear),
    )
}

const CONSOLE_CSS: &str = "nav{display:flex;gap:6px}ul{list-style:none;margin:0;padding:0;\
font:12px/1.5 Consolas,'Cascadia Mono',monospace}\
li{display:flex;gap:12px;padding:4px 16px;border-bottom:1px solid var(--nyx-border);border-left:3px solid transparent}\
time{color:var(--nyx-ghost)}.msg{flex:1;white-space:pre-wrap;word-break:break-word}\
.src{color:var(--nyx-dim);max-width:40%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}\
.err{border-left-color:#ff6b6b;background:rgba(255,107,107,.08)}.err .msg{color:#ff8f8f}\
.warn{border-left-color:#e6c07b;background:rgba(230,192,123,.07)}.warn .msg{color:#e6c07b}\
.info{border-left-color:var(--nyx-aurora)}.dbg .msg{color:var(--nyx-dim)}";

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(level: Level, text: &str) -> Entry {
        Entry { level, text: text.into(), source: String::new(), time: "00:00:00".into() }
    }

    #[test]
    fn parses_console_api() {
        let json = r#"{"type":"warning","args":[{"type":"string","value":"a"},{"type":"number","value":42},
            {"type":"object","description":"Object"},{"type":"number","unserializableValue":"NaN"},{"type":"undefined"}],
            "stackTrace":{"callFrames":[{"url":"https://e.com/app.js","lineNumber":9}]}}"#;
        let e = parse_event("Runtime.consoleAPICalled", json, "12:00:01").expect("entry");
        assert_eq!(e, Entry {
            level: Level::Warning,
            text: "a 42 Object NaN undefined".into(),
            source: "https://e.com/app.js:10".into(),
            time: "12:00:01".into(),
        });
        let err = parse_event("Runtime.consoleAPICalled", r#"{"type":"error","args":[]}"#, "t").expect("e");
        assert_eq!((err.level, err.text.as_str(), err.source.as_str()), (Level::Error, "", ""));
    }

    #[test]
    fn parses_exceptions_and_log_entries() {
        let json = r#"{"timestamp":1,"exceptionDetails":{"text":"Uncaught","url":"https://e.com/x.js","lineNumber":0,
            "exception":{"description":"TypeError: x is undefined"}}}"#;
        let e = parse_event("Runtime.exceptionThrown", json, "t").expect("e");
        assert_eq!((e.level, e.text.as_str(), e.source.as_str()), (Level::Error, "TypeError: x is undefined", "https://e.com/x.js:1"));
        let log = r#"{"entry":{"source":"network","level":"error","text":"Failed to load resource","url":"https://e.com/a.png"}}"#;
        let e = parse_event("Log.entryAdded", log, "t").expect("e");
        assert_eq!((e.level, e.source.as_str()), (Level::Error, "https://e.com/a.png"));
        assert_eq!(parse_event("Log.entryAdded", r#"{"entry":{"level":"verbose","text":"v"}}"#, "t").map(|e| e.level), Some(Level::Debug));
        for (ev, json) in [("Runtime.consoleAPICalled", "{}"), ("Runtime.evaluate", r#"{"type":"log"}"#), ("Log.entryAdded", "[]"), ("Log.entryAdded", "x")] {
            assert_eq!(parse_event(ev, json, "t"), None, "{ev} {json}");
        }
    }

    #[test]
    fn text_is_bounded() {
        let big = "é".repeat(MAX_TEXT);
        let json = serde_json::json!({"type":"log","args":[{"type":"string","value":big}]}).to_string();
        let e = parse_event("Runtime.consoleAPICalled", &json, "t").expect("e");
        assert!(e.text.len() <= MAX_TEXT + '…'.len_utf8() && e.text.ends_with('…'));
    }

    #[test]
    fn ring_buffer_keeps_last_500() {
        let mut log = Log::default();
        for i in 0..CAPACITY + 20 {
            log.push(entry(Level::Info, &i.to_string()));
        }
        assert_eq!(log.iter().len(), CAPACITY);
        assert_eq!(log.dropped, 20);
        assert_eq!(log.iter().next().map(|e| e.text.as_str()), Some("20"));
        assert_eq!(log.iter().last().map(|e| e.text.as_str()), Some("519"));
        log.clear();
        assert_eq!((log.iter().len(), log.dropped), (0, 0));
    }

    #[test]
    fn filters() {
        assert_eq!(Filter::parse("errors"), Filter::Errors);
        assert_eq!(Filter::parse("<x>"), Filter::All);
        assert!(Filter::Errors.keeps(Level::Error) && !Filter::Errors.keeps(Level::Warning));
        assert!(Filter::Infos.keeps(Level::Debug) && !Filter::Infos.keeps(Level::Error));
        assert!(Filter::All.keeps(Level::Warning));
        assert_eq!(url(3, Filter::Warnings), "https://nyx.localhost/console?tab=3&level=warnings");
    }

    #[test]
    fn page_escapes_and_filters() {
        let mut log = Log::default();
        log.push(entry(Level::Error, "<img src=x onerror=alert(1)>"));
        log.push(entry(Level::Info, "bonjour"));
        let html = page_html(2, "https://e.com/<x>", Some(&log), Filter::Errors);
        assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;") && !html.contains("<img"));
        assert!(!html.contains("bonjour"), "filtré");
        assert!(html.contains("https://e.com/&lt;x&gt;"));
        assert!(html.contains("class=\"f on\" href=\"https://nyx.localhost/console?tab=2&amp;level=errors\""));
        assert!(html.contains("href=\"https://nyx.localhost/console/clear?tab=2&amp;level=errors\""));
        assert!(!html.contains("<script") && !html.contains("<input") && !html.contains("<form"));
        assert!(html.contains("http-equiv=\"refresh\""));
        assert!(page_html(2, "", None, Filter::All).contains("Onglet fermé"));
        assert!(page_html(2, "", Some(&Log::default()), Filter::All).contains("Aucun message"));
        assert!(CONSOLE_CSP.starts_with("default-src 'none'") && !CONSOLE_CSP.contains("script-src"));
    }
}
