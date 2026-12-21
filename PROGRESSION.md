# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Release 1.0.7 prête, NON publiée : `_3dstest/exe_107d/` — HEAD `4a4696c`, `PKLab.exe` sha256 `59ea0815cdbc…`, `PKLab-x86_64.AppImage` `bfbb7324bcac…`, `notes_1.0.7_en.md`. `python app\check_release.py _3dstest\exe_107d --notes _3dstest\exe_107d\notes_1.0.7_en.md` = RELEASE OK (version interne AppImage vérifiable seulement sous Linux ; après publication : `--online`).
- Mise à jour obligatoire : écran plein page `#majGate` à chaque démarrage (vérification, installation forcée, nouvel essai 5/10/20/40/60 s, aucun bouton). Hors ligne, mode source ou test (`canUpdate` faux) : on laisse passer.
- Linux : `paths.APPIMAGE` -> `apply_exe_update` remplace l'AppImage (asset `PKLab-x86_64.AppImage`).
- Garde de mise à jour (`b021e2a`) : après remplacement exe/AppImage, l'ancien fichier (`.old`) est relancé avec `--update-guard <pid> <version>`, lance la nouvelle version et attend `/api/update-ok` (envoyé par la page) 180 s. Plantage ou délai -> retour à l'ancienne, `maj_rejet.json`, relance. Fermeture normale (code 0) = pas d'échec. Mise à jour légère : 90 s après `/api/update-reloading` sans confirmation -> `_drop_light_update` + rejet. `<!-- pklab:optional -->` dans les notes de release = obligation coupée. Progression `/api/update-progress`. « Quoi de neuf » une fois après mise à jour (`pklab.seenVersion`).
- Rapports d'erreur facultatifs (`4a4696c`, Codex Astra, relu) : réglage `crash-setting.json` désactivé par défaut, `app/crash_report.py` (nettoyage, 10/session, 10 s), relais `app/social_crash.py` (validation stricte, 20/profil/24 h, 5000 signatures, 30 jours). Lecture : `deploy_relais.sh crashes` (hors dépôt, retiré du commit public).

## Testé / NON testé
263 tests OK (16,5 s) sur `C:\pkmn` après `4a4696c`. Linux réel (WSL, AppImage `bfbb7324bcac`) : `_3dstest/verif_20dec/appimage_guard_run.sh` -> plantage = retour arrière + rejet + relance OK ; démarrage confirmé = garde terminée, `.old` supprimé. `appimage_selfupdate.sh` : remplacement AppImage OK. Navigateur (Playwright, /api simulé) : écran, progression, « Quoi de neuf ».
NON testé : garde sous Windows (renommage de l'exe en cours, `taskkill /T`), vraie release GitHub, consentement des rapports dans la vraie fenêtre, relais avec `social_crash`.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1 avec le dépôt, ne jamais recopier le fichier entier ; modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py`, `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.

## Commits et déploiement
Non poussés depuis `origin/main` (`3449610`) : `c9d4608` … `4a4696c` (7 commits). Push = accord utilisateur.
Relais : déployé le 21/12 avec `coop_kick` (sauvegarde `/root/pklab-relais.WwoCyO`). À REDÉPLOYER avec `social_crash.py` (accord utilisateur) AVANT de diffuser la 1.0.7, sinon les rapports sont refusés (sans gêne pour le joueur).

## Problèmes ouverts et prochaine étape
- Accord utilisateur : déployer le relais, pousser, publier la 1.0.7 (fichiers aux noms exacts `PKLab.exe`, `PKLab-x86_64.AppImage`), puis `check_release.py --online`.
- HUD BW2 vide contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` pendant un tel combat requise.
- À valider en réel : captures envoyées au PC, enterrement, retrait coop, mises à jour, rapports d'erreur.
