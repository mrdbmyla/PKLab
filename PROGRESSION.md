# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Réparateur T8, interface (`dda25be`) : bouton « Diagnostiquer » dans l'éditeur de save (aussi proposé si le chargement échoue), dialogue modal (focus piégé, Échap, manette), rapport par niveau, cases cochées seulement pour les corrections sûres (suppression, recalculs et `ctr_` jamais cochés, garde `srSafeDefault`), « Réparer » envoie `path`, `sha256`, `fixes`, puis résultat (copie créée) et nouveau diagnostic. FR/EN/ES : 127 clés par langue.
- Réparateur de save (diagnostic + réparation, sans interface) : `app/save_repair.py`, API `/api/save-diagnose` et `/api/save-repair` (garde `_save_editor_mutation`, sha256 du diagnostic, copie `<save>.avant_reparation-AAAAMMJJ-HHMMSS[-n]` sans toucher au `.bak`, `atomic_write`, re-diagnostic). Correctifs liés : sélection 4G (principal+secondaire), slot 3G chargé par le jeu, secours 5G préservé. Commits `8de3dba` à `5578f36`.
- Navigation manette standard dans l'interface : `04277f8`, 5 tests Chromium headless OK, focus visible sur capture ; suite 366 tests OK, jscheck 7 blocs OK. NON testé avec une vraie manette, WebView2 ou en jeu.
- Affichage des EV (Gen 3 à 7) et de la Puissance Cachée (Gen 2 à 7) sur la carte de chaque Pokémon, à côté des IV : `app/mon_stats.py` (formules), décodage `engine.py` / `azahar_reader.py` / `mgba_gen3_bridge.lua`, rendu `pklab.html` (`renderEvs`, `renderHiddenPower`), traductions EN/ES. Gen 2 : Stat Exp non lue, Puissance Cachée seule. Données absentes : rien d'affiché.
- Avant : récupération melonDS après arrêt (`3b59666`, `b846180`, `f8cf2e2`), pseudo Jersey 10 (`4e01562`).

## Testé / NON testé
- Interface du réparateur : `tests/playwright_save_repair.py` 2 tests OK (API simulée : ouverture, cases, Tab/Maj+Tab/Échap, manette, corps POST, résultat, rendu EN/ES), captures `_3dstest/ui_fix/repair_fr.png`, `repair_fr_result.png`, `repair_en.png` ; 439 tests, `playwright_gamepad.py` 5 OK, `playwright_library.py` OK, jscheck 7 blocs OK. NON testé : save chargée avec succès puis diagnostiquée (seul le chargement en échec est simulé), vrai serveur, WebView2, vraie manette, en jeu.
- Réparateur : 439 tests OK (`tests/test_save_blocks.py`, `test_save_repair.py`, `test_save_repair_api.py`, saves synthétiques `tests/save_fixtures.py`) dans les deux copies, pyflakes propre. Copies réelles `_3dstest` dans %TEMP% : 27 saves diagnostiquées sans faux positif, 5 corruptions volontaires réparées (5G restaurée à l'octet près). NON testé en jeu ni via l'interface.
- 362 tests OK (dont `tests/test_mon_stats.py`, 20 tests) ; pyflakes propre sur les Python modifiés. Les trois contrôles HTML échouent sur `324cfc6` et passent sur la version actuelle. Écarts dépôt/source `app.py` 13/1, `shiny4.py` 2/0.
- NON testé en jeu : EV/Puissance Cachée sur de vrais jeux (Gen 3 Lua vérifié sur mémoire simulée via WSL `lua5.4`, Gen 4/5/6 sur structures synthétiques ; capture `_3dstest/ui_fix/ev_fr.png`, `ev_en.png`), récupération réelle, coop, FPS et handles GDI réels. Tests de panne sur fichiers temporaires et API simulées. `tests/playwright_library.py` exécuté : 2 tests OK.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.


## Commits et exécutables
- Non poussés (réparateur) : `8de3dba`, `cb14f13`, `6074fc4`, `b4cafe6`, `7420f18`, `fd6d228`, `cceeeca`, `fa12769`, `25b84a5`, `5578f36`, `d78a527` (notes), `dda25be` (interface).
- Tout est poussé : `origin/main` = `bc872c8`, CI verte.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107l/` — HEAD `9430b16` (bouton Amis, pseudo coop Jersey 10, récupération .mlN.sav durcie + lecture seule), `PKLab.exe` `70ee7b16c633…`, `PKLab-x86_64.AppImage` `a776da25b4e4…`, `notes_1.0.7_en.md`. RELEASE OK, smoke AppImage OK, CI verte. Anciens exe_107b..k supprimés.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : à tester en vrai (save réellement abîmée, réparée par l'interface puis chargée en jeu). Limite : émulateur externe sur la même save non détecté.
- L'utilisateur publie la 1.0.7 depuis `exe_107l` puis `check_release.py --online`. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai `.mlN.sav` sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
