# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — refonte du site public
- `e82b693` : nouvelle direction visuelle claire indigo pour accueil, aide et confidentialité EN/FR/ES. Contenus, liens, routes et téléchargements conservés; captures réelles, navigation et contenus d’aide restent présents. Ajout de `docs/DESIGN.md`, carrousel accessible au clavier et pause au focus.
- Corrigé un décalage entre les pages source et le contenu déjà publié : les pages source disaient v1.0.4 / 0 sur 63; les valeurs conservées du dépôt publié sont v1.0.6 / 0 sur 66 (même date et rapport VirusTotal du dépôt).
- Corrigé le débordement horizontal du bouton VirusTotal dans la section sombre à 320 px (`max-width` borné après son retrait de 48 px).
- Vérifications : suite Python 814 passés, 0 échec, 1 ignoré. Playwright Chromium 16/16 : accueils EN/FR/ES à 320, 768, 1024 et 1440 px; aides EN/FR/ES à 320 px (19 articles, confidentialité, images); carrousel Espace et `prefers-reduced-motion`. Aucun débordement, image cassée ni erreur JS. Les 9 fichiers `site_pklab`/`github/docs` correspondent; `git diff --check` OK.
- NON vérifié : téléphone réel, lecteur d’écran, polices Google en ligne (bloquées pendant le test local), rendu GitHub Pages après publication. NON testé en jeu. Aucun push ni release.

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
- Aucun blocage technique. Rendu sur appareil réel et revue par lecteur d’écran non vérifiés.

## Prochaine étape
- Après publication manuelle du commit `e82b693`, vérifier les routes EN/FR/ES et les polices sur le site en ligne et sur un téléphone réel.
