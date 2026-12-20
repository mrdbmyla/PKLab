# PKLab — État du projet (20/12/2026)
Règles : `AGENTS.md`. Source : `C:\pkmn` ; historique Git : `C:\pkmn\github`. Commits locaux uniquement.

## Dernière étape
- `6553f36` : constat « cache de cartes non atomique » démontré en partie. `gen3_maps.py` et `gen4_maps.py` écrivaient les fichiers téléchargés (et, gen3, le PNG et le JSON de métadonnées) directement avec `open(cible, "wb")` ; une écriture interrompue laissait un fichier tronqué, ensuite relu comme valide pour toujours (`JSONDecodeError` permanent). Correctif : `_write_atomic` (fichier temporaire voisin, `fsync`, `os.replace`, nettoyage).
- Non concernés : `ctr_maps.py` (PNG déjà tmp + `os.replace`), `gen5_maps.py` et rendu gen4 (PNG tmp + `os.replace` ; JSON écrit avant le remplacement du PNG, donc un JSON tronqué n'est jamais associé à un PNG publié). Seul reste mineur : nom `.tmp` fixe dans gen4/gen5/ctr (deux processus simultanés), non modifié.
- `tests/test_map_cache_atomic.py` : 4 tests (RED initial : 2 échecs + 1 erreur ; GREEN : 4 OK). Suite : `Ran 76 tests — OK` ; pyflakes des 3 fichiers OK.

## Testé / NON testé
- Fautes simulées (écriture qui échoue à mi-parcours) sur copies temporaires ; aucun réseau réel, aucune carte réelle, ni PKLab lancé. Comportement Linux NON vérifié (`os.replace` atomique sur les deux selon la doc Python).
- NON testé en jeu, dans un exe. Aucun build, push, release, déploiement.
## Tranche en cours
Aucune ; aucun test RED restant.

## Travail à préserver
- Correctif natif melonDS NON validé : `app/app.py`, `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.
- Aucun de ces fichiers modifié ici. Ne pas les copier entiers dans Git ; correctif ciblé dans les deux copies selon `AGENTS.md`.

## Commits non poussés / exes
- 39 commits locaux au-dessus de `origin/main` après le commit de ce relais (38 mesurés après `6553f36`). Aucun push.
- Aucun exe construit ici. Repères antérieurs NON revérifiés : `work/native-melonds-guard/pklab-dist/PKLab.exe` sha256 `da8f5be58a36…` ; 1.0.5 dans `FINAL/release-1.0.5/`, `PKLab.exe` `85f7cef1f86c…`, AppImage `ae86e3c16f03…`, tag prévu `5b83b0d`. Ces binaires ne contiennent pas les nouveaux correctifs.

## Problèmes ouverts
- Restent à revalider depuis la revue : numpy absent de la CI ; B12 clé AES hôte-invité connue des sièges 2-3 (aucune intervention ici).
- Déploiement relais IONOS NON effectué. Ancien état : serveur sans `4f88559`/`f99d3e3` ; empreinte actuelle NON vérifiée. Publication/déploiement exige autorisation et comparaison des modules relais à jour.
- Livraison 1.0.5 et correctif natif melonDS restent à décider/valider ; ne pas construire ni publier sans demande.

## Prochaine étape précise
Revalider « numpy absent de la CI » (`.github/workflows/tests.yml` : numpy est importé par `gen3_maps`, `gen4_maps` ; `requirements.txt`), reproduire avant correctif ; puis l'éventuel nom `.tmp` fixe des caches PNG gen4/gen5/ctr.