# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — refonte du site public et maquette locale
- `e82b693` : nouvelle direction visuelle claire indigo pour accueil, aide et confidentialité EN/FR/ES. Contenus, liens, routes et téléchargements conservés; captures réelles, navigation et contenus d’aide restent présents. Ajout de `docs/DESIGN.md`, carrousel accessible au clavier et pause au focus.
- Corrigé un décalage entre les pages source et le contenu déjà publié : les pages source disaient v1.0.4 / 0 sur 63; les valeurs conservées du dépôt publié sont v1.0.6 / 0 sur 66 (même date et rapport VirusTotal du dépôt).
- Corrigé le débordement horizontal du bouton VirusTotal dans la section sombre à 320 px (`max-width` borné après son retrait de 48 px).
- Maquette locale `site_pklab\experience.html` inspirée de la vidéo de référence : navigation capsule Combat / Carte / Pokémon / Coop, captures réelles PKLab et scène colorée par état. Non commitée et non publiée afin de garder le site public inchangé.
- Détecteur Impeccable : `[]`. Suite Python : `python -B -m unittest discover -s tests -q` — 814 tests exécutés, 0 échec, 1 ignoré.
- NON vérifié : rendu navigateur, interactions, responsive et `prefers-reduced-motion` de `experience.html` (l’ouverture du nouveau fichier a été refusée par la politique de prévisualisation du navigateur). Téléphone réel, lecteur d’écran, polices Google en ligne et rendu GitHub Pages après publication non vérifiés. NON testé en jeu. Aucun push ni release.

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
- La maquette `site_pklab\experience.html` attend une prévisualisation navigateur autorisée et une vérification des quatre états aux largeurs 320, 375, 768, 1024 et 1440 px.
- Rendu sur appareil réel et revue par lecteur d’écran du site public non vérifiés.

## Prochaine étape
- Ouvrir `C:\pkmn\site_pklab\experience.html` dans un navigateur autorisé; vérifier les quatre boutons, images, liens, absence de débordement aux largeurs indiquées et `prefers-reduced-motion`, sans publier la maquette.
