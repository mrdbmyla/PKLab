# PKLab — relais du 30/12/2026
Source : `C:\pkmn`; dépôt : `C:\pkmn\github`. Répondre en français.

## Dernière étape — accueil public VirusTotal et CTA
- Dans `github/docs/index.html`, `fr/index.html`, `es/index.html`, les liens VirusTotal pointent vers le SHA-256 officiel v1.1.0 `6ce822a75445542776f1454fe1cc380347cce276c0e14141ca43eb3a023822ed`. Les anciennes affirmations `0/66` ont été supprimées; aucun rapport correspondant n'est annoncé sans preuve.
- Dans `github/docs/css/site.css`, le CTA de démo est plus grand et reste visible, pleine largeur sur mobile. Les visuels Friends/Co-op/Soul Link étaient déjà distincts; associations inchangées.
- Vérifications statiques : deux liens/hash par page, aucun ancien hash ni `0/66`, assets distincts présents; captures EN/FR/ES desktop/mobile relues. Les six captures temporaires ont été supprimées. Fins de ligne des pages HTML rétablies en LF; `git diff --check` propre.
- Tests : `python -B -m unittest discover -s tests -q` — 813 exécutés, 0 échec, 1 ignoré. Commit local `a4371a5` (`docs: update homepage VirusTotal and demo CTA`).
- NON testé en jeu; aucune ROM/émulateur lancé. Aucune publication distante : la règle du dépôt interdit le push. Branche après commit : `main`, ahead 373, behind 1.

## Tranche en cours
Aucune.

## Travail à préserver
- SDL3 dans `C:\pkmn\rust`; `rust_miroir\rust\crates\pklab-app\src\routes.rs`.
- Correctif natif melonDS : `app\app.py`, `app\shiny4.py`, `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip`. Ne pas toucher sans demande.

## Exes construits
- Aucun exe construit pendant cette étape. Exe antérieur : `_3dstest\rust_exe_115z\PKLab.exe`, SHA-256 `6ce822a75445...`, déjà envoyé.

## Problèmes ouverts
- Le test Rust `ctr::a_3ds_soul_link_lives_through_a_hunt_and_a_return` a échoué de façon intermittente dans deux exécutions précédentes du workspace complet, mais passe seul; cause inconnue. Non retesté ici.
- Le commit du site reste local/non publié; ne pas pousser selon `C:\pkmn\AGENTS.md`.

## Prochaine étape précise
Ne rien publier. Si une étape de publication autorisée est ultérieurement demandée, synchroniser d'abord `main` avec son retard d'un commit, puis publier uniquement après validation de la politique du dépôt.
