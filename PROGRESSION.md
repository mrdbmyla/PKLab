# PKLab — relais du 30/12/2026
Source : `C:\pkmn`; dépôt : `C:\pkmn\github`. Répondre en français.

## Dernière étape — fusion de main et corrections vérifiées
- Fusion sans réécriture de `origin/main` (commit distant `e2a6f8b`) dans les 374 commits locaux; merge `7e39f68`. `origin/main` est ancêtre de `main`; branche locale en avance de 376 commits, aucun retard.
- Commit `8fc7b29` limite `Game::position` aux jeux dont l’adresse de position est vérifiée (Y, OR, S, US). Les variantes X, AS, M et UM restent non prises en charge; le test ciblé passe.
- Accueil EN/FR/ES : hash VirusTotal v1.1.0 officiel conservé, aucune détection non confirmée annoncée, CTA de démo agrandi, images Friends/Co-op/Soul Link distinctes. `docs/DESIGN.md` correspond au thème fusionné.
- Visuels desktop/mobile des trois langues relus; Impeccable `detect` = `[]`; vérifications statiques et `git diff --check` propres.

## Tests
- Python : `python -B -m unittest discover -s tests -q` — 813 tests, 0 échec, 1 ignoré.
- Pyflakes sur les fichiers Python suivis : succès.
- Rust Windows, toolchain 1.100.1 : `cargo fmt --check`, Clippy strict et `cargo test --locked -- --test-threads=1` réussis; 883 tests passés, 0 échec, 27 ignorés. Le test Coop 3DS précédemment intermittent a passé cette fois.
- NON exécuté : job Linux de la CI; NON testé en jeu. La démo iframe semblait vide dans les captures locales; chargement HTTP/public non vérifié.

## Tranche en cours
Aucune.

## Travail à préserver
- SDL3 dans `C:\pkmn\rust`; `rust_miroir\rust\crates\pklab-app\src\routes.rs`.
- Correctif natif melonDS : `app\app.py`, `app\shiny4.py`, `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip`. Ne pas toucher sans demande.

## Exes construits
- Aucun exe construit pendant cette étape. Exe antérieur : `_3dstest\rust_exe_115z\PKLab.exe`, SHA-256 `6ce822a75445...`, déjà envoyé.

## Problèmes ouverts
- Le push est expressément autorisé par l’utilisateur, mais pas encore tenté. `git credential-manager github list` n’a pas confirmé de compte; ne pas prétendre que l’authentification est disponible.
- Le rendu iframe en contexte HTTP/public et le job CI Linux restent non vérifiés.

## Prochaine étape précise
Tenter le push non forcé de `main` vers `origin/main`; si l’authentification bloque, conserver les commits locaux et documenter la reprise. Si le push réussit, vérifier le SHA distant et les workflows.
