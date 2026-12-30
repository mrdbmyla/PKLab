# PKLab — relais du 30/12/2026
Source : `C:\pkmn`; dépôt : `C:\pkmn\github`. Répondre en français.

## Dernière étape — publication du site
- Commit publié sur `origin/main` : `e2a6f8b` (`docs: publish localized homepage updates`), préparé dans un worktree isolé depuis `1f541c9`. Le `main` local (363 commits en avance) n’a pas été poussé ni modifié par cette publication.
- GitHub Pages a signalé `success` pour le SHA `e2a6f8bad110e8ba0938b0295fb66c4cb93f478b`. Les routes publiques EN/FR/ES servent les nouvelles pages.
- Vérifié dans Chromium en production : chaque démo passe à la rencontre suivante (« wild Wurmple », « Chenipotte sauvage », « Wurmple salvaje »); ressources de l’iframe en HTTP 200; aucune erreur console sur les essais frais. Une ancienne version restait en cache navigateur, un rechargement sans cache a affiché la version publiée.
- Publication limitée à 2 190 fichiers sous `docs/`. Aucun exe, ROM ou fichier de sauvegarde publié. Les captures exposant un chemin Windows, un profil/code ami et un nom d’utilisateur ROM ont été exclues de la copie publique et remplacées par les visuels génériques existants. Originaux locaux inchangés.
- Suite Python : `python -B -m unittest discover -s tests -v` — 813 tests passés, 0 échec, 1 ignoré.
- NON testé en jeu : aucune ROM ni aucun émulateur utilisés; la démo web est une simulation préenregistrée.

## Tranche en cours
Aucune.

## Travail à préserver
- SDL3 dans `C:\pkmn\rust`; `rust_miroir\rust\crates\pklab-app\src\routes.rs`.
- Correctif natif melonDS : `app\app.py`, `app\shiny4.py`, `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip`. Ne pas toucher sans demande.

## Exes construits
- Aucun exe construit ou publié pendant cette étape. Exe antérieur : `_3dstest\rust_exe_115z\PKLab.exe`, SHA-256 `6ce822a75445...`, déjà envoyé.

## Problèmes ouverts
- Le test Rust `ctr::a_3ds_soul_link_lives_through_a_hunt_and_a_return` a échoué de façon intermittente dans deux exécutions précédentes du workspace complet, mais passe seul; cause inconnue. Ce point n’a pas été retesté dans cette étape.

## Prochaine étape précise
Valider la perte et la reprise de focus avec une manette sous Linux graphique, puis lancer la suite Rust workspace séquentielle.
