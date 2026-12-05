//! Page « Mots de passe » (`https://nyx.localhost/motsdepasse`) : sites et
//! noms d'utilisateur enregistrés dans le coffre, ouverte depuis les
//! Paramètres (ligne « Mots de passe enregistrés » ou résultat de la
//! recherche, `#p<id>` : identifiant mis en évidence).
//!
//! Les mots de passe eux-mêmes ne sont JAMAIS dans la page : Nyx les
//! remplit sur le site. Données échappées ; liens « Ouvrir le site »
//! seulement pour un nom d'hôte valide.

use nyx_core::theme;
use nyx_core::url::html_escape;
use vault::Login;

const PAGE_CSS: &str = "*,*::before,*::after{box-sizing:border-box;margin:0;padding:0}\
html,body{background:var(--nyx-void);color:var(--nyx-text)}\
body{font-family:Inter,\"Segoe UI Variable Text\",\"Segoe UI\",system-ui,sans-serif;-webkit-font-smoothing:antialiased;padding:56px 28px 96px}\
.wrap{max-width:640px;margin:0 auto}\
h1{font-size:28px;font-weight:200;letter-spacing:.12em;background:linear-gradient(135deg,var(--nyx-star),var(--nyx-aurora));\
-webkit-background-clip:text;background-clip:text;-webkit-text-fill-color:transparent}\
.sub{color:var(--nyx-dim);font-size:12.5px;margin-top:8px;line-height:1.5}\
.top{display:flex;gap:10px;align-items:center;margin:26px 0 14px}\
#f{flex:1;padding:11px 14px;border-radius:12px;color:var(--nyx-text);outline:none;font:inherit;font-size:14px;\
background:color-mix(in srgb,var(--nyx-raised) 80%,transparent);border:1px solid var(--nyx-border)}\
#f:focus{border-color:color-mix(in srgb,var(--nyx-aurora) 45%,transparent)}\
a.back{color:var(--nyx-aurora);font-size:13px;text-decoration:none}\
.pw{display:flex;align-items:center;gap:14px;padding:12px 14px;border-radius:14px;margin-top:6px;\
background:color-mix(in srgb,var(--nyx-surface) 70%,transparent);border:1px solid color-mix(in srgb,var(--nyx-border) 60%,transparent);\
transition:background .5s,border-color .5s}\
.pw[hidden]{display:none}\
.pw.hit{border-color:color-mix(in srgb,var(--nyx-aurora) 60%,transparent);background:color-mix(in srgb,var(--nyx-aurora) 9%,var(--nyx-surface))}\
.dot{width:30px;height:30px;border-radius:9px;display:grid;place-items:center;flex-shrink:0;font-weight:600;font-size:13px;\
color:var(--nyx-void);background:linear-gradient(135deg,var(--nyx-nebula),var(--nyx-aurora))}\
.txt{flex:1;min-width:0}.site{font-size:14px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}\
.user{font-size:12px;color:var(--nyx-dim);margin-top:2px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}\
.b{padding:6px 12px;border-radius:9px;font:inherit;font-size:12px;cursor:pointer;text-decoration:none;white-space:nowrap;\
background:var(--nyx-raised);border:1px solid var(--nyx-border);color:var(--nyx-dim)}\
.b:hover{color:var(--nyx-text)}.none{color:var(--nyx-ghost);font-size:13px;margin-top:18px}\
@media (prefers-reduced-motion:reduce){.pw{transition:none}}";

/// Filtre local (site, nom d'utilisateur), « Copier l'identifiant »,
/// identifiant visé par `#p<id>` mis en évidence.
const PAGE_JS: &str = "(function(){'use strict';\
const rows=[...document.querySelectorAll('.pw')],f=document.getElementById('f'),none=document.getElementById('none');\
const fold=s=>s.normalize('NFD').replace(/[\\u0300-\\u036f]/g,'').toLowerCase();\
f.addEventListener('input',()=>{const t=fold(f.value.trim());let n=0;\
rows.forEach(r=>{const ok=!t||fold(r.dataset.k).includes(t);r.hidden=!ok;if(ok)n++;});none.hidden=n>0||!rows.length;});\
document.querySelectorAll('[data-copy]').forEach(b=>b.addEventListener('click',()=>{\
navigator.clipboard.writeText(b.dataset.copy).then(()=>{b.textContent='Copié';});}));\
const id=/^#p(\\d+)$/.exec(location.hash);const hit=id&&document.getElementById('p'+id[1]);\
if(hit){hit.classList.add('hit');hit.scrollIntoView({block:'center'});setTimeout(()=>hit.classList.remove('hit'),2400);}\
})();";

/// Nom d'hôte sûr pour un lien `https://` (lettres, chiffres, `.`, `-`).
fn link_host(domain: &str) -> Option<&str> {
    let d = domain.trim();
    let ok = !d.is_empty()
        && d.len() <= 253
        && d.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && !d.starts_with(['.', '-']);
    ok.then_some(d)
}

/// Page complète (`logins` : identifiants du coffre, sans secret).
pub fn page_html(logins: &[Login]) -> String {
    let rows: String = logins
        .iter()
        .map(|l| {
            let site = l.domain.trim();
            let title = site.strip_prefix("www.").unwrap_or(site);
            let initial = title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            let user = if l.username.is_empty() { "—" } else { &l.username };
            let open = link_host(site).map_or_else(String::new, |h| {
                format!("<a class=\"b\" href=\"https://{}/\">Ouvrir le site</a>", html_escape(h))
            });
            let copy = if l.username.is_empty() {
                String::new()
            } else {
                format!("<button type=\"button\" class=\"b\" data-copy=\"{}\">Copier l'identifiant</button>", html_escape(&l.username))
            };
            format!(
                "<div class=\"pw\" id=\"p{id}\" data-k=\"{key}\"><span class=\"dot\" aria-hidden=\"true\">{initial}</span>\
                 <div class=\"txt\"><div class=\"site\">{title}</div><div class=\"user\">{user}</div></div>{copy}{open}</div>",
                id = l.id,
                key = html_escape(&format!("{site} {}", l.username)),
                initial = html_escape(&initial),
                title = html_escape(title),
                user = html_escape(user),
            )
        })
        .collect();
    let empty = if logins.is_empty() {
        "<p class=\"none\">Aucun mot de passe enregistré. Nyx propose d'enregistrer l'identifiant après une connexion ; \
         Paramètres › Mots de passe et coffre › Importer, pour reprendre ceux d'un autre navigateur.</p>"
    } else {
        ""
    };
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"><title>Mots de passe — Nyx</title>{tokens}\
         <style>{PAGE_CSS}</style></head><body><div class=\"wrap\"><h1>Mots de passe</h1>\
         <p class=\"sub\">{n} enregistré{s} dans le coffre chiffré. Les mots de passe ne s'affichent jamais ici : \
         Nyx les remplit tout seul sur le site.</p>\
         <div class=\"top\"><input id=\"f\" type=\"search\" placeholder=\"Filtrer par site ou identifiant\" \
         aria-label=\"Filtrer par site ou identifiant\" autocomplete=\"off\" spellcheck=\"false\">\
         <a class=\"back\" href=\"https://nyx.localhost/settings#cat-coffre\">Paramètres</a></div>\
         {rows}{empty}<p class=\"none\" id=\"none\" hidden>Aucun identifiant ne correspond.</p></div>\
         <script>{PAGE_JS}</script></body></html>",
        tokens = theme::ROOT,
        n = logins.len(),
        s = if logins.len() > 1 { "s" } else { "" },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(id: i64, domain: &str, username: &str) -> Login {
        Login { id, domain: domain.into(), username: username.into() }
    }

    #[test]
    fn lists_sites_and_usernames_escaped() {
        let html = page_html(&[
            login(1, "www.github.com", "ada@exemple.fr"),
            login(2, "<script>x</script>", "\"><img>"),
            login(3, "javascript:alert(1)", ""),
        ]);
        assert!(html.contains("id=\"p1\"") && html.contains("<div class=\"site\">github.com</div>"));
        assert!(html.contains("href=\"https://www.github.com/\""));
        assert!(html.contains("data-copy=\"ada@exemple.fr\""));
        assert!(!html.contains("<script>x") && html.contains("&lt;script&gt;x"));
        assert!(!html.contains("\"><img>"));
        assert!(!html.contains("href=\"https://javascript"), "lien seulement pour un hôte valide");
        assert!(html.contains("3 enregistrés"));
        assert!(!html.contains("{{"));
    }

    #[test]
    fn empty_vault() {
        let html = page_html(&[]);
        assert!(html.contains("Aucun mot de passe enregistré") && html.contains("0 enregistré dans"));
    }

    /// Page pour le banc Playwright `tests/chrome/reglages.mjs` : écrite
    /// dans `NYX_PASSWORDS_OUT` si la variable existe.
    #[test]
    fn passwords_page_for_harness() {
        let html = page_html(&[
            login(7, "github.com", "ada@exemple.fr"),
            login(9, "www.impots.gouv.fr", "1234567"),
            login(12, "mastodon.social", "ada"),
        ]);
        assert!(html.contains("id=\"p12\""));
        if let Some(path) = std::env::var_os("NYX_PASSWORDS_OUT") {
            std::fs::write(path, html).expect("page des mots de passe écrite");
        }
    }

    #[test]
    fn hosts_for_links() {
        assert_eq!(link_host(" a-b.example.fr "), Some("a-b.example.fr"));
        for bad in ["", "-a.fr", ".a.fr", "a.fr/x", "a b.fr", "a.fr:8080"] {
            assert_eq!(link_host(bad), None, "{bad}");
        }
    }
}
