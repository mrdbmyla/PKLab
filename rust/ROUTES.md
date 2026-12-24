# Contrat HTTP et réglages de PKLab (référence : `app\app.py`)

Lu dans `Handler` (`app.py:7444-8181`). `pklab-app` = caisse du socle. « Accroche » = la route passe d'abord par le trait `Live` ; sans jeu elle rend la réponse indiquée.

Parties GB, GBA et DS : l'accroche est `src/play.rs` (24/12/2026). Branchés : lancement, arrêt, `detect-status`, `pokemon_battle_data.json`, volume, place de l'image, question de fermeture, vitesse, états rapides, triches, touches, manettes, écrans DS. Pas encore : cartes à télécharger, chances de capture, chasse x4, 3DS, coop (`coop_direct_unreachable`). Tout chargement d'état passe par `src/gate.rs` (`Rule`, `Loading`), où se branchera la règle des échanges ; `Live::run()` donne l'identifiant neuf de chaque lancement. Écart voulu avec Python : une position hors limites donne « Emplacement du Pokémon invalide ».

## Règles communes

| Règle | Valeur |
|---|---|
| Écoute | `127.0.0.1:PORT`, `PORT` = `PKLAB_PORT` ou 8731 ; port pris = boîte « PKLab est déjà ouvert. » puis fin (verrou d'instance unique) |
| Méthodes | GET, HEAD, POST ; toute autre = 501 HTML, avant tout contrôle |
| Hôte | `Host` égal à `localhost:PORT` ou `127.0.0.1:PORT`, sinon 403 corps vide |
| Origine | `Origin` absent ou `http://` + un des deux hôtes, sinon 403 |
| Site | `Sec-Fetch-Site` absent, `same-origin` ou `none`, sinon 403 |
| Jeton | aucun dans l'application Python ; aucun ajouté |
| En-têtes | `X-Frame-Options: DENY`, `Content-Security-Policy: frame-ancestors 'none'`, `X-Content-Type-Options: nosniff` sur toute réponse |
| Corps | JSON objet de 0 à 32 Mo, sinon traité comme `{}` ; longueur illisible = `{}` |
| Panne interne | 500 `{"ok": false, "error": "Requête invalide"}` |
| Réponse JSON | `application/json`, ASCII échappé (`json.dumps`) |
| Chemin | comparé brut, requête comprise : `/api/saves?x=1` n'est pas `/api/saves` (404). Exceptions « préfixe » marquées `*` |
| POST inconnu | 404 corps vide ; GET inconnu = fichier statique ou 404 HTML |

Fichiers statiques : `BASE_DIR` puis dossier des ressources ; `Last-Modified`, 304 ; dossier sans `/` final = 301, dossier = `index.html` ou 404 ; segments `..`, avec séparateur ou lecteur ignorés.

## GET

| Chemin | Paramètres | Réponse | Fourni par |
|---|---|---|---|
| `/api/crash-setting` | | `{ok, enabled}` | pklab-app |
| `/pokemon_battle_data.json` (requête ignorée) | | dernier état, sinon `{"game":null,"tick":0,"battleType":null,"mons":[],"playerMons":[]}` | accroche (pklab-live) |
| `/api/emulators` | | `{embed, engines: [{key, label, romExt, romExts}]}` | pklab-app |
| `/api/roms`* | `engine`, `rescan=1` | `{roms: [chemin], found: [{path, engine, game, modified}], scanning}` | pklab-rom |
| `/api/state1`* | `engine`, `rom` | `{exists}` | pklab-save (états) |
| `/api/battles`* | `rom`, `count` | `{n}` ou `{battles, live}` | pklab-live (journal) |
| `/api/journal`* | `rom` | `{journal}` | pklab-live (journal) |
| `/api/state-screen`* | `engine`, `rom` | PNG `no-store`, 404 HTML | pklab-app |
| `/api/last-screen`* | `rom`, `engine` | PNG `no-store`, 404 HTML | pklab-app |
| `/api/rom-fiche` | | fiche de la ROM en cours, sinon `{ok: false}` | accroche |
| `/api/saves` | | `{saves: [{path, name, game}]}` | pklab-rom |
| `/api/rando-roms` | | `{roms: [{path, game, name, engine}]}` | pklab-rom |
| `/api/shiny-roms` | | idem + `odds` | pklab-rom |
| `/api/created-roms` | | `{roms: [{path, name, game, engine, kind, tradeOnly, odds, seed, report, date}]}` | pklab-rom |
| `/api/shiny4-status` | | `{active, found, loading, kept, slots, timing, speed, online, quickState, available}` | accroche |
| `/api/update-progress` | | `{done, total}` | accroche (updater) |
| `/api/check-update`* | `local=1` | `{ok, version, configured, …}` ; hors ligne `ok: false` + `error` | pklab-app (`local=1`), accroche |
| `/api/embedded-menu` | | `{menu}` ; en jeu, une entrée qui ouvre `src/panel.js` | accroche |
| `/api/game-settings` | | `{ok, error, model, settings: {ds, gb, pad, screens}, preview}` ; propre à Rust | accroche |
| `/api/game-pads` | | `{held, pads}` ; suspend la manette en jeu 0,6 s ; propre à Rust | accroche |
| `/api/cheats` | | `{cheats: [{key, label, on, off}]}` | accroche |
| `/api/detect-status` | | `{detected: false, game: null}` | accroche |
| `/api/azahar-install` | | `{state, done, total, error, installed}` | pklab-app ; téléchargement : accroche |
| `/api/volume` | | `{available, volume, muted}` | accroche |
| `/api/fast-forward` | | `{available, speed, speeds, fps, autoReset}` | accroche |
| `/api/minimap` | | `{}` | accroche |

## POST

| Chemin | Corps | Réponse | Fourni par |
|---|---|---|---|
| `/api/crash-setting` | `enabled` booléen ; `application/json`, 1 à 128 octets, sinon 400 | `{ok, enabled}` | pklab-app |
| `/api/crash` | `kind: "js"`, `message`, `stack` ; 1 à 65536 octets, sinon 400 | `{ok: true}` ou 400 | pklab-app ; envoi : pklab-net |
| `/api/season5` | `season` 0-3 ou null | `{ok}` ; faux sans jeu 5G | pklab-app + accroche |
| `/api/coop/battle-video` | `application/json`, 1 à 8192 octets, sinon 400 | flux binaire ou 404 | accroche (pklab-net) |
| `/api/coop` | idem ; `action` | `{ok, …}` ou `{ok: false, error}` ; `collision` réglable sans jeu | pklab-app (`collision`), accroche |
| `/api/social` | idem ; `action` | sans profil `{ok: true, ready: false}` | accroche (pklab-net) |
| `/api/lang` | `lang` fr/en/es, sinon en | `{ok, lang}` | pklab-app |
| `/api/redetect` | | `{ok: true}` | accroche |
| `/api/give-cheat` | `cheat` | `{ok, error}` ; « Aucun jeu détecté » | accroche |
| `/api/volume` | `volume`, `muted` | `{ok, available}` | accroche |
| `/api/fast-forward` | `speed` | `{ok, speed}` | accroche |
| `/api/embed-visibility` | `visible`, `overlay` | `{ok}` | accroche |
| `/api/social-game-layout` | `drawer` ]0 ; 0,75] ou null, `compact`, `spectating` | `{ok: true}` ou 400 | pklab-app (contrôle), accroche |
| `/api/confirm-quit-to-library` | | `{choice}` ; `nosave` sans jeu | accroche |
| `/api/state1-batch` | `items: [{engine, rom}]`, 200 au plus | `{items: [{exists, mtime}]}` | pklab-save |
| `/api/launch` | `engine`, `rom`, `loadState`, `coopSession`, `coopReplace` | `{ok, error, newGame, rom}` | pklab-app (contrôles), accroche |
| `/api/save-load` | `path` | `{ok, gen, game, family, problems, readOnly, bag, dex, ext, baseStats, tradeEvolutions, tradeRom, shinyForced, trainer, party, boxes, boxNames, backup}` | pklab-save |
| `/api/save-reveal` | `path` | `{ok}` | pklab-app |
| `/api/save-write` | `path`, `money`, `bag`, `dex`, `edits` | `{ok, error}` | pklab-save |
| `/api/save-export-mon` | `path`, `where`, `name` | `{ok, file}` | pklab-save |
| `/api/save-import-mon` | `path`, `where`, `file` | `{ok, file}` | pklab-save |
| `/api/save-create-mon` | `path`, `where`, `species`, `level`, `nature`, `shiny`, `moves` | `{ok}` | pklab-save |
| `/api/save-remove-mon` | `path`, `where` | `{ok}` | pklab-save |
| `/api/save-restore` | `path` | `{ok, changed, kept}` | pklab-save |
| `/api/save-diagnose` | `path` | `{ok, game, sha256, report}` | pklab-save |
| `/api/save-repair` | `path`, `sha256`, `fixes` | `{ok, changed, backup, sha256, report}` | pklab-save |
| `/api/save-size` | `path` | `{ok, …analyse}` | pklab-save |
| `/api/save-convert` | `path`, `sha256` | `{ok, path, name, folder, size}` | pklab-save |
| `/api/save-copies` | `path` | `{ok, sha256, player, copies}` | pklab-save |
| `/api/save-copy-restore` | `path`, `name`, `sha256`, `copySha256` | `{ok, backup, sha256}` | pklab-save |
| `/api/save-pick` | | `{ok, path}` | pklab-app (dialogue) |
| `/api/rando-pick`, `/api/shiny-pick` | | `{ok, rom}`, `{ok: false, cancelled}` ou erreur | pklab-app |
| `/api/pick-rom` | | `{path}` | pklab-app |
| `/api/trade-rom` | `path` ou `save` | `{ok, out, count, saveCopied, saveWarning, engine, game}` | pklab-rom |
| `/api/randomize` | `path`, `options`, `name`, `copySave`, `nuzlocke` | `{ok, out, report, saveCopied, engine, seed, game, changes, starters}` | pklab-rom |
| `/api/shiny-make` | `path`, `value`, `name`, `copySave` | `{ok, out, change, saveCopied, engine, game}` | pklab-rom |
| `/api/battles/clear` | `rom` | `{ok}` | pklab-live (journal) |
| `/api/journal` | `rom`, `nuzlocke`, `route`, `status` | `{ok, journal}` | pklab-live (journal) |
| `/api/attention` | | `{ok}` ; faux sans jeu | accroche |
| `/api/notify` | `title`, `body` | `{ok}` | pklab-app |
| `/api/created-rom-delete` | `path` ou `paths` | `{ok, error}` ou `{ok, deleted, failed}` | pklab-app (corbeille) |
| `/api/created-rom-action` | `path`, `what` = `folder`, `report` | `{ok}` | pklab-app |
| `/api/open-link` | `key` (liste fermée de 9 liens) | `{ok}` | pklab-app |
| `/api/open-report` | `path` `.txt` à côté d'une ROM connue | `{ok}` | pklab-app |
| `/api/apply-update` | | `{ok: false, needExe: true, error}` sans mise à jour connue | accroche (updater) |
| `/api/update-ok`, `/api/update-reloading`, `/api/open-update` | | `{ok: true, confirmed}`, `{ok: true}`, `{ok: false}` | accroche (updater) |
| `/api/azahar-install` | | état | accroche |
| `/api/shiny4-start`, `-quit`, `-reset`, `-keep` | `i` pour keep | `{ok, error}` | accroche |
| `/api/stop` | | `{ok: true}` | accroche |
| `/api/sidebar` | `collapsed`, `band` | `{ok: true}` | accroche |
| `/api/game-settings` | `action` = `set`, `reset` ; `part` = `ds`, `gb`, `pad`, `screens` ; `button`, `code`, `input`, `screens` | comme la lecture ; propre à Rust | accroche |
| `/api/quick-state` | `action` = `save`, `load` | `{ok, error}`, tous jeux ; propre à Rust | accroche |
| `/api/nds-quick-state` | `action` = `save`, `load` | `{ok: false}` sans jeu DS | accroche |
| `/api/embedded-menu-command` | `id` | `{ok}` | accroche |

## Fichiers et réglages enregistrés

`BASE_DIR` : `PKLAB_TEST_DATA_DIR` si `PKLAB_PORT=8732` ; dossier de l'exe s'il contient `pklab.html` ; sinon `%LOCALAPPDATA%\PKLab`. Mêmes noms et mêmes formats que Python : retour possible sans conversion.

| Fichier | Contenu | Écrit par |
|---|---|---|
| `webview_data\` | profil WebView2, donc `localStorage` : langue, accueil, options de la page | fenêtre |
| `crash-setting.json` | `{"enabled": bool}` | pklab-app |
| `coop_collision.json` | `{"enabled": bool}` | pklab-app |
| `saison5.json` | `{jeu: 0-3}` | pklab-app |
| `created_roms_dirs.json` | liste de dossiers | pklab-app |
| `save-editor-edits.json` | `{sauvegarde normalisée: ns}` | pklab-app |
| `rom_index.json` | index des ROMs | pklab-rom |
| `journal\*.json` | journal et combats par ROM | pklab-live |
| `screens\*.png` | captures | pklab-app (recadrage), boucle de jeu |
| `melonds_states\` | états rapides scellés | pklab-save |
| `coop-trades\*.json` | échanges en cours (lus pour bloquer l'éditeur) | pklab-net |
| `pokemon_exportes\` | dossier des exports | pklab-app |
| `detection.log`, `.old` au-delà de 2 Mo | journal | pklab-app |
| `maj_installee.json` | mise à jour légère | updater, non porté |
| `.emulator_pid`, `gen3_raw.json`, `mgba_social_input.lock` | émulateurs | boucle de jeu, non portée |
| `%LOCALAPPDATA%\PKLabSocial\profile.json` ou `PKLAB_SOCIAL_CONFIG` | profil social | pklab-net |

Langue : non enregistrée par l'application ; la page l'envoie par `/api/lang` (anglais avant). Variables lues : `PKLAB_PORT`, `PKLAB_TEST_DATA_DIR` (avec 8732 seulement), `PKLAB_RES_DIR`.
