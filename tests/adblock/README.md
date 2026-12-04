# Banc NyxGuard (pubs, popups, redirections, anti-bloqueur)

`stream.html` imite un site de streaming agressif : popunder au clic,
redirection automatique sans geste, iframe de régie, iframe tierce qui
tente `window.open`, bannières (classe/id génériques, règle du site,
`:has-text`, insertion tardive), mur anti-bloqueur et configuration de
popunder lue en ligne. `filters.txt` contient les règles correspondantes
(syntaxe uBlock Origin).

`run.mjs` charge la page dans Chrome via Playwright, trois fois :
sans protection, réseau seul (NyxGuard ≤ 0.5) et NyxGuard renforcé. Les
décisions viennent du **vrai code Rust** (`nyx_ffi::guard_api`, exemple
`guard_oracle`) ; `assets/nyxguard/content.js` est injecté en début de
document avec un pont `nyxguard` simulé (comme `addWebMessageListener`),
et les scriptlets du cadre principal sont amorcés avant la page (comme
`addDocumentStartJavaScript` par hôte).

```sh
NODE_PATH=$(npm root -g) node tests/adblock/run.mjs   # CHROME_PATH=… si besoin
```

Code de sortie 0 si toutes les défenses tiennent. Résultat de référence :

| Mesure | Sans protection | NyxGuard 0.5 (réseau seul) | NyxGuard renforcé |
|---|---|---|---|
| Requêtes publicitaires chargées | 5 | 3 | 0 |
| Popups chargés / refusés | 2 / 0 | 2 / 0 | 0 / 1 |
| Redirections suivies / bloquées | 1 / 0 | 1 / 0 | 0 / 1 |
| `window.open` d'iframe | ouvert | ouvert | refusé |
| Bannières visibles (dont 2 stickers inconnus des listes) | 8 / 8 | 8 / 8 | 0 / 8 |
| Contenu légitime intact | oui | oui | oui |
| Mur anti-bloqueur | non | **oui** | non |
| Config popunder (popMagic) | armée | armée | neutralisée |

Ouverture manuelle (sans les hôtes `*.example`) : `python3 -m http.server`
dans ce dossier puis `http://<ip>:8000/stream.html` depuis Nyx Android.
