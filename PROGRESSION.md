# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Pseudo coop (`plain_name`) en Jersey 10, 18 px, lissé, contour (28,32,46) 2 px, ombre floue (`00a4db9`) : rendu Pillow de toute la fenêtre (icônes combat/échange, carré `cap`) + `UpdateLayeredWindow` alpha par pixel. Repli GDI (ancien Trebuchet) si Pillow/police absents, caractère non couvert (CJK) ou échec d'affichage. Badge DS, `BattleChatToast`, `TradeWindow`, `SpriteWindow` inchangés. Police + OFL dans `data/fonts/` (embarqués par le spec, l'AppImage et `prep_build` via `data/`).
- RÉEL Windows (fenêtre Tk de test, pas d'émulateur) : `_3dstest/fonts_mock/real_nameplate.py` → `reel_3b18.png`, `reel_3b18_x2.png`, `reel_3b18_zoom.png`, `reel_3b18_apres.png` : aucune frange magenta, clic sur le texte → fenêtre du pseudo, pixel transparent → fenêtre dessous, déplacement/hide/close OK. NON testé : vraie partie coop, mGBA/Azahar, échelle DPI ≠ 100 %, exe.
- Le texte est ~5 px plus haut qu'avant (marge d'ombre sous le texte), position/gap inchangés.
- Couleur de la casquette (solo, GBC→DS) développée puis RETIRÉE à la demande de l'utilisateur (« c'est pas fou ») : `7637b87` remet `app/`, `tests/`, `pklab.html` exactement comme à `5dca17f`. Historique conservé (`85693cb`..`22c5c0b`) si on veut la reprendre. Le carré de couleur coop au-dessus de la tête (`bw2_coop_nameplate.py`) est inchangé ; chantier « vraie couleur en coop » abandonné par l'utilisateur.
- Gardés : `5dca17f` bouton Amis en haut de la colonne de gauche ; `383cf0b` liste « Mes ROMs créées » ; `35fffee` saves DS toujours en `.sav` (RelocSRAM=false + `adopt_relocated_save`).

## Testé / NON testé
- 326 tests OK (avant la tranche police : 314 indiqués), pyflakes propre (`app.py`, `melonds_states.py`), jscheck 7 blocs sans erreur. Écart `app/app.py` dépôt/source 13/1.
- NON testé en jeu : bouton Amis (vu seulement par Playwright 1920×1009), récupération `.mlN.sav` sur vrais fichiers.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.

## Commits et exécutables
- Poussé jusqu'à `464811e`. Locaux NON poussés : `5dca17f`..`00a4db9` (+ ce relais). Aucun exe avec la nouvelle police.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107j/` — HEAD `f70fa85` (bouton Amis, pseudo coop Jersey 10, sans casquette), `PKLab.exe` `9756e130bcd7…` (contient `Jersey10-Regular.ttf`), `PKLab-x86_64.AppImage` `cb68cfeabcb4…`, `notes_1.0.7_en.md`. `check_release.py` = RELEASE OK, smoke AppImage OK. `exe_107i` et antérieurs périmés.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- L'utilisateur publie la 1.0.7 depuis `exe_107j` ; pousser les commits sur accord.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
