# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Demande : optimiser, réduire les pertes de FPS, retirer les moyens de faire planter PKLab et les émulateurs. Deux audits (robustesse 14 constats, Claude Opus ; perf 15 constats, Codex Astra) puis correctifs en tranches TDD (RED puis GREEN), un commit chacune.
- Robustesse (orchestrateur) : `421b46b` image de calque mGBA lue une fois ; `4b7d69b` peek/swap gen3 bornés EWRAM/IWRAM ≤ 0x1000 ; `ada96b8` soin/échange gen3 refusés si état de combat inconnu ; `35c8c77` verrou social mGBA horodaté (expire 5 s, rafraîchi par `poll_loop`, effacé au démarrage) ; `b00ee69` vitesse jamais écrite sur une valeur inconnue (`_SpeedTargetLost`) ; `67731da` `osdep.stop_tree` envoie WM_CLOSE (fenêtres même intégrées) avant terminate ; `ea36b27` `maj_installee.json` malformé ignoré ; `513c10f` `.emulator_pid` avec heure de création du processus (`osdep.process_start`) ; `0758ab7` corps HTTP bornés 32 Mo + menu émulateur limité aux ID existants ; `7d50944` fils manette/chien de garde/hasard ×4 survivent aux exceptions ; `67f7e7d` équipe DS revalidée avant triche/soin.
- Perf (orchestrateur) : `6df0742` priorité normale jusqu'à ×20 (basse seulement à ×100) ; `4445260` pas de recherche d'apparence coop gen3 en solo ; `b4dcb4c` instantané Lua ≤ 8/s et verrou ≤ 15/s par seconde réelle ; `37cb402` OAM gen3 décodé une fois par image.
- Perf/UI (Codex Astra, relu) : `470c806` scans PV DS épuisés sautés + recul dialogue 5G ; `6784133` double scan melonDS supprimé ; `5e7f77f` spectateur 30 i/s + qualité JPEG réutilisée ; `367c947` MutationObserver ignore cartes/compteurs ; `d9139c5` boucles UI sérialisées, réponses périmées ignorées, `coopApi` 6,5 s ; `c9d8c2c` rafraîchissements suspendus page masquée, statut ×4 ralenti.
- Contre-revue (Claude Opus, session de l'audit) puis reprises : `aee3092` soin gen3 de nouveau permis si l'état de combat est inconnu (régression évitée), `swap` refusé en combat (gen2/gen3) ; `c33da72` triches DS argent/repousse avant le premier Pokémon ; `c8772ff` délai 6,5 s seulement pour les consultations coop (`COOP_QUICK`), actions longues sans délai comme avant, garde `null` dans `shiny4Refresh` ; `7f772df` échec du balayage du sac gen3 mémorisé 3 s. CI : `e42656b` Pillow ajouté à la CI + test WM_CLOSE indépendant du lanceur venv, `9aaf7b5` import inutile.
- Demande suivante : saves DS parfois en `.ml1.sav` ; liste « Mes ROMs créées » cassée. `383cf0b` liste de sélecteurs CSS orpheline (`#libBar .lb-views button.on,` ~l.2229) fusionnée dans la règle grille de `#libraryScreen` → `.lx-btn`/filtres en grille ; refermée + test `tests/test_css_selector_lists.py`, vérifié Playwright `_3dstest/ui_fix/roms_test.py`. `35fffee` `[Savestate] RelocSRAM = false` forcé (config principale + ×4) et `melonds_states.adopt_relocated_save` au lancement melonDS : adopte un `.mlN.sav` plus récent de même taille (ancien `.sav` → `<sav>.<mtime>.bak`, écriture temp+fsync+replace), égarés renommés `.bak` ; test `tests/test_melonds_reloc_save.py`.
- Livrables 1.0.7, NON publiés : `_3dstest/exe_107g/` — HEAD `35fffee`, `PKLab.exe` `6c61692ee973…`, `PKLab-x86_64.AppImage` `153bc7110cca…`, `notes_1.0.7_en.md`. `check_release.py` = RELEASE OK, smoke AppImage OK. `exe_107d/e/f` périmés.

## Testé / NON testé
314 tests OK (305 aussi aussi dans un venv avec seulement les dépendances de la CI). CI GitHub verte sur `9aaf7b5` (`48a0ab0` était rouge : Pillow absent de la CI, lanceur venv). pyflakes propre sur les fichiers modifiés. Lua 5.4 (WSL) : syntaxe des deux ponts + bancs `_3dstest/verif_20dec/lua_bounds.sh`, `lua_lock.sh` (verrou + plafond), `lua_oam.sh` (cache OAM) OK. WM_CLOSE testé avec de vraies fenêtres Win32 (normale et enfant). AppImage : `appimage_smoke.sh` OK (version 1.0.7, interface servie). Codex : Chromium headless sur l'UI avec /api simulé.
NON testé en jeu : récupération `.mlN.sav` sur de vrais fichiers, aucun gain FPS mesuré, aucun émulateur lancé ; masque OAM, plafond Lua, priorité, fermeture propre de melonDS/mGBA/Azahar réels. NON testé : garde de mise à jour sous Windows, vraie release GitHub.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1 avec le dépôt, ne jamais recopier le fichier entier ; modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py`, `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.

## Commits et déploiement
Poussé jusqu'à `35fffee` (accord utilisateur du 21/12). Relais inchangé (déployé le 21/12, sauvegarde `/root/pklab-relais.0VW7Pm`).

## Problèmes ouverts et prochaine étape
- L'utilisateur publie la 1.0.7 depuis `exe_107g`, puis `check_release.py --online`.
- Risque signalé par la revue, NON vérifié en jeu : Exp. Share DS (`nds_reader.py:79-105`, `_exp_all_loop`) réécrit du code ARM alors que le JIT melonDS est actif en solo ; à reproduire avant toute correction. Fermeture de la fenêtre pouvant geler ~15 s (`send_save_state_hotkey` + `stop_tree`). `findLiveParty`/`probeGMain` rebalayent périodiquement en cas d'échec (saccades, pas de plantage).
- Restent de l'audit (non faits) : restauration automatique des patchs d'entrée melonDS/Azahar si PKLab plante (l'émulateur orphelin est déjà tué au démarrage suivant) ; perf 6 (budget de la recherche RNG ×4), 7 (afficher le repli JIT coop), 9 (profondeur DS 15–30 Hz), 12 (RPC Azahar), 13 (lectures DS groupées), 14 (cartes DOM par carte), 15 (cache rencontres carte).
- Utilisateur : pas de cas précis de chute de FPS ; priorité = moins de plantages sans dégrader le logiciel.
- HUD BW2 vide contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
