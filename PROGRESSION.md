# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Relecture indépendante des trois fonctions du réparateur : PUBLIABLE, 6 points corrigés, un commit chacun, NON poussés : `c748e6f` (« Restaurer l'original » : copie datée unique, rien écrit si déjà identique, garde émulateurs, relecture), `fc687e8` (copie Émeraude refusée sur Rubis/Saphir et inversement), `682a9a4` (hash juste avant le remplacement), `abfb8fb` (RetroArch, DeSmuME, NO$GBA), `ba9650b` (données inconnues après SharkPort/GameShark SP), `73d9d9a` (2G : copie sans horloge signalée).
- Bug trouvé en vérifiant le point 2 : `d5b3b92` (éditeur 3G : argent et sac d'une Rubis/Saphir avec Tour de Combat lus avec une fausse clé). PAS relu par un tiers.
- Avant : `5e8c65d` (Tout vérifier), `040b043` (Anciennes copies), `682f47f` (Vérifier la taille), `bed2656` (lecture seule si save et ROM se contredisent).

## Testé / NON testé
- 538 tests OK (1 ignoré : lien symbolique, droits Windows), pyflakes propre, jscheck 7 blocs OK, Playwright bibliothèque 2, manette 5, réparateur 22 OK ; écart `app.py` 13/1.
- Copies réelles 2G à 7G (63 contenus distincts) : aucune taille saine signalée, 74 conversions et 98 retraits de surplus identiques, 0 anomalie. Rubis et Saphir réelles reconnues RS.
- NON testé : vraie Émeraude avec une partie (les nôtres sont vierges), vraie Rubis avec Tour de Combat (octets posés sur une vraie copie) ; vrais RetroArch, DeSmuME, NO$GBA ouverts ; vrai fichier `.dsv`/`.duc`/`.sps`/`.gsv` ; save restaurée, convertie ou réparée chargée en jeu ; WebView2 ; vraie manette.
- Limites : fichiers choisis à la main et copies converties sortent de la liste à la fermeture de PKLab ; un `.gsv` réel suivi de données inconnues est refusé par prudence.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.


## Commits et exécutables
- Poussés le 21/12 (réparateur) : `8de3dba` … `5578f36`, `d78a527`, `dda25be`, `0d7fb98`, revue `92464fa` … `6148757`, `27bf2fe`, contre-revue `00349e0` … `b41dd44`, `6c07961`, `bed2656` et ce commit de notes.
- Tout est poussé : `origin/main` = `bc872c8`, CI verte.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107q/` — HEAD `649033b` (bibliothèque et fenêtres d'outils ajustées à l'écran sans défilement, `tests/playwright_fit.py` ; carte « Réparateur de sauvegarde » dans Outils + Tout vérifier, Anciennes copies, Vérifier la taille ; éditeur 3G en lecture seule si la ROM Rubis/Saphir ou Émeraude contredit la save ou si l'argent dépasse 999 999) (en plus de 9430b16 : EV + Puissance Cachée, navigation manette, réparateur de save relu 2× par Codex Astra = publiable, éditeur en lecture seule si save/ROM contradictoires), `PKLab.exe` `0f1f211a6e03…`, `PKLab-x86_64.AppImage` `c2a59152c2fc…`, `notes_1.0.7_en.md`. RELEASE OK, smoke AppImage OK, 542 tests + 4 Playwright OK. Poussé jusqu'à `53069d3`, CI verte ; `9abd7b0` et tous les suivants NON poussés. `exe_107l`..`exe_107p` supprimés.
- L'exe 107o ne contient PAS les commits du réparateur depuis `5e8c65d` : refaire un build pour les inclure.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : à tester en vrai (save réellement abîmée, réparée par l'interface puis chargée en jeu). Émulateur externe désormais refusé (NON testé avec un vrai processus).
- L'utilisateur publie la 1.0.7 depuis `exe_107q` puis `check_release.py --online`. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai `.mlN.sav` sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
