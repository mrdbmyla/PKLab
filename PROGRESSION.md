# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Revue indépendante du réparateur : 9 points de perte de données corrigés, un commit chacun, non poussés : `92464fa` (sélection 4G selon pret), `f3a3e7c` (FRLG par 0xAC, JP refusé), `6c05ab9` (identification par la save, ROM contradictoire refusée, 2G strict), `69a8f85` (miroir 5G, 2G restauration seule), `6b4b352` (`g5_checksum` / restauration jamais cochée), `7f337b0` (pas de mélange), `481243c` (rien coché sans preuve ROM, liste fermée `SR_SAFE` dans l'UI, `#srMixed`, +27 clés EN/ES), `2d81105` (contrôle final par lieu + zones d'octets + Pokémon non ciblés), `6148757` (émulateur ouvert → refus, échec fermé ; sha256 revérifié avant `os.replace`).
- Avant : réparateur T0–T8 (`8de3dba`…`5578f36`, `d78a527`, `dda25be`, `0d7fb98`), navigation manette `04277f8`, EV/Puissance Cachée.

## Testé / NON testé
- 467 tests OK, pyflakes propre, jscheck 7 blocs OK, Playwright bibliothèque 2, manette 5, réparateur 2 OK. Copies réelles (%TEMP%\opencode\repair\real3, real4) : 45 saves, mêmes copies/familles qu'avant, aucune correction proposée ; corruptions rejouées : 5G restauration et somme rendent l'original à l'octet près, 3G recalcul ok, 4G recalcul refusé à juste titre.
- NON testé : save réparée chargée en jeu ou émulateur ; détection d'émulateur et revérification du hash seulement avec des simulations ; aucune vraie save Émeraude (0xAC) ; UI seulement avec /api simulée, pas WebView2 ni vraie manette.
- Écart `app.py` dépôt/source toujours 13/1.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.


## Commits et exécutables
- Non poussés (réparateur) : `8de3dba` … `5578f36`, `d78a527`, `dda25be`, `0d7fb98`, puis revue `92464fa` … `6148757` et ce commit de notes.
- Tout est poussé : `origin/main` = `bc872c8`, CI verte.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107l/` — HEAD `9430b16` (bouton Amis, pseudo coop Jersey 10, récupération .mlN.sav durcie + lecture seule), `PKLab.exe` `70ee7b16c633…`, `PKLab-x86_64.AppImage` `a776da25b4e4…`, `notes_1.0.7_en.md`. RELEASE OK, smoke AppImage OK, CI verte. Anciens exe_107b..k supprimés.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : à tester en vrai (save réellement abîmée, réparée par l'interface puis chargée en jeu). Émulateur externe désormais refusé (NON testé avec un vrai processus).
- L'utilisateur publie la 1.0.7 depuis `exe_107l` puis `check_release.py --online`. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai `.mlN.sav` sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
