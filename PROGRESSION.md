# PKLab — relais du 30/12/2026
Source : `C:\pkmn`; dépôt : `C:\pkmn\github`. Répondre en français.

## Dernière étape — accueil local VirusTotal et captures
- Modifié localement `site_pklab/index.html`, `fr/index.html`, `es/index.html`, `css/home.css`: le lien VirusTotal cible le SHA-256 officiel de `PKLab.exe` v1.1.0 (`6ce822a75445542776f1454fe1cc380347cce276c0e14141ca43eb3a023822ed`); les anciens liens/mentions `0/66` ont été retirés. Aucun rapport du nouveau hash n’a été confirmé, le texte parle donc d’une recherche.
- Les trois onglets amis utilisent des visuels différents et vérifiés : `assets/friends.jpg`, `assets/coop.jpg`, `assets/soul-link.jpg`. Le lien d’essai est un bouton plus grand, pleine largeur sur mobile.
- Rendu Impeccable capturé en EN/FR/ES aux tailles 1440×900 et 390×844; visuels relus, textes et vignettes visibles sans débordement. Vérification statique : trois pages, deux liens par page vers le hash courant, aucun ancien hash/0-66, neuf associations distinctes vers les fichiers présents. `unittest discover -s tests -q`: 813 tests exécutés, 0 échec, 1 ignoré.
- `site_pklab` n’est pas un dépôt Git. Changements gardés en local; `C:\pkmn\github\docs` et GitHub Pages non modifiés/non publiés. Prévisualisation intégrée `workspace://` non fiable (cache/chargement d’images); les captures Impeccable locales sont la vérification visuelle.
- NON testé en jeu : cette étape ne lance ni ROM ni émulateur.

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
Ne pas publier le site sans demande explicite. Si demandé, reporter les corrections ciblées dans `C:\pkmn\github\docs` EN/FR/ES, puis vérifier les routes publiques; garder la validation Rust du focus Linux comme tâche distincte.
