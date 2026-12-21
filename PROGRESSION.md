# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Réglages → Couleur de la casquette : Origine par défaut, 10 couleurs, FR/EN/ES, mémorisé par localStorage. Au démarrage solo normal GBC/GBA/DS seulement. Hors état rapide, coop, ×4, 3DS. Sur ROM non reconnue ou patch voisin mGBA, message et lancement ordinaire.
- `app/cap_color.py` : correctif BPS mGBA en mémoire, copie privée homonyme melonDS avec `SaveFilePath` d'origine. Le chemin de référence PKLab reste celui de l'original. Palettes communes à des vêtements ; GBC : accent de la tenue et PNJ rouges, aussi bleus sur Cristal. RF/VF : bandeau pour la fille.
- Commits locaux non poussés : `5dca17f` (bouton Amis, préexistant), `85693cb` GBC/GBA, `c36676f` DS, `2166d00` préparation, `a3ea284` lancement, `435ac89` tests lancement, `708d218` interface, `89e39ce` noms TEX0 exacts. Aucun push ni déploiement.

## Testé / NON testé
- 326 tests OK, pyflakes propre, jscheck 7 blocs sans erreur, Playwright Chromium simulé 8732 FR/EN/ES (clavier, persistance, requêtes). `_3dstest/caps/` : `check.png` avant/après des 14 copies FR, `colors.png` dix teintes DS, `fr.png` réglages.
- Tests cachés et muets : mGBA, 8 jeux, mots de palette modifiés vérifiés à l'image 30 et `.sav` près de la ROM de test. melonDS 1.1 démarré sur Diamant, Platine, SoulSilver, Blanche, Noire 2 et Blanche 2, configuration vérifiée. Perle, HeartGold et Noire : archives synthétiques uniquement. Autres langues de ROM NON vérifiées.
- NON testé en jeu : rendu sur la carte, transitions, écriture/relecture de sauvegarde DS, coop, échanges, ×4, états rapides, Linux. Aucun changement de ROM utilisateur.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1 conservé, modifier les deux copies par script comme `_3dstest/caps/both.py`), `app/shiny4.py`, `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.

## Exécutables
Aucun build. Livrables antérieurs `_3dstest/exe_107g/` (35fffee, sans casquettes) : `PKLab.exe` `6c61692ee973…`, `PKLab-x86_64.AppImage` `153bc7110cca…` selon relais précédent. Publication et `check_release.py --online` à confirmer.

## Problèmes ouverts et prochaine étape
- Compléter `_3dstest/caps/dslive.py` sur une copie de partie en cours : vérifier le rendu sur carte et la sauvegarde `.sav` d'origine après fermeture/reprise et retour à Origine. Chercher des copies de test des trois jeux manquants si disponibles.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash, optimisations 6/7/9/12–15. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
