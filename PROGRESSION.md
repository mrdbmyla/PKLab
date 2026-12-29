# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — dix directions de maquette locale
- La refonte publique précédente reste au commit `e82b693`; elle n’a pas été modifiée dans cette étape. Le relais documentaire précédent est `67a7a1b`.
- Créé `site_pklab\experience-10.html`, planche de dix compositions différentes (affiche, atlas, coop, planche d’étude, bureau, duel, pellicule, console, index, décor pixel). Chaque proposition s’ouvre en grand; la planche propose navigation clavier et commandes natives.
- Les captures viennent de `site_pklab\assets`; liens d’aide vérifiés dans `fr\help.html`. La planche n’est pas commitée ni publiée pour préserver le site public.
- Vérifications : 10 éléments `article`; syntaxe JavaScript `node --check` OK; Impeccable : un avertissement advisory `repeating-gradient stripes`, aucun diagnostic de contraste. Suite : `python -B -m unittest discover -s tests -q` — 814 tests exécutés, 0 échec, 1 ignoré.
- NON vérifié : rendu navigateur, zoom, interaction réelle, responsive et lecteur d’écran; la politique a refusé la prévisualisation intégrée. NON testé en jeu. Aucun push ni release.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- Aucun pour cette étape.

## Problèmes ouverts
- Prévisualiser `experience-10.html` dans un navigateur autorisé avant de choisir une direction; en particulier contrôler le rendu réduit du prototype 07 « Le fil de la partie ».
- Rendu sur appareil réel et revue par lecteur d’écran du site public non vérifiés.

## Prochaine étape
- Ouvrir `C:\pkmn\site_pklab\experience-10.html` dans un navigateur autorisé; choisir une direction, puis ne prototyper cette piste qu’après vérification visuelle.
