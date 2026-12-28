# PKLab — 28/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — thème aléatoire au démarrage
- `27a9585` : à chaque nouvelle session de page, choix aléatoire parmi les 3 fonds existants (`bleu`, `noir`, `clair`) et les 8 accents fixes existants. La paire est écrite dans `localStorage` pour que les réglages et l’affichage la reflètent.
- `sessionStorage` garde un marqueur pendant la session du WebView : un rechargement de page conserve la paire; un nouveau contexte repart avec un nouveau tirage. Accent « jeu » exclu du tirage pour que le lancement d’un jeu ne modifie pas ensuite l’accent pendant la session.
- Tests : suite Python `814` passés, `0` échec, `1` ignoré; `pyflakes tests/test_teintes.py tests/playwright_library.py` OK. Playwright source `tests.playwright_library` 6/6, dont reload stable et deux sessions avec tirages contrôlés distincts. Même suite contre l’exe Rust empaqueté : 6/6, aucun fichier intégré manquant.
- Exe empaqueté depuis `27a9585`, testé : `_3dstest\rust_exe_110x\PKLab.exe`, SHA-256 `7A0B9EA50323…`; LocalSend confirmé vers Handsome Raspberry.
- NON testé en jeu (changement UI seulement). Aucun changement de version/release ni push.

## Coop 3DS (état conservé)
- Centrage des pseudos corrigé en `d1b613f`, suivi `7cab2d2`; vérifié sur copies Soleil et Ultra-Soleil. Hauteur `+145` heuristique; les autres éditions et caméras 6G ne sont pas validées.
- Huit éditions RO/AS/Y/X/S/M/US/UM ont leurs profils, boîtes et lecteurs de position. Coop à deux vue en jeu sur RO, Y, S et US. X, AS, M, UM : Coop réelle NON testée.
- Aucun test Internet deux PC, 3/4 joueurs ou sessions longues.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Prochaine étape
- Aucune action technique requise pour le thème. Au prochain lancement, vérifier avec l’utilisateur que fond et accent changent bien; conserver ses préférences manuelles en cours de session.
