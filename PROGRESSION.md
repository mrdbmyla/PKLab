# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape - visite guidée spotlight (29/12)
- Remplacé les cartes de démonstration par la visite plein écran choisie dans `_3dstest\tuto_alternatives\1_visite.html` : capture de bibliothèque/jeu, zone spotlight, bulle et navigation, 14 étapes en FR/EN/ES. Les cinq sujets ajoutés sont réorganisation d’équipe, fiche technique, triches, vitesse et aide clavier/manette; aucune action de jeu n’est déclenchée.
- Modifiés : `data\tuto.js`, `data\tuto.css`, `data\tuto\biblio.png`, `data\tuto\jeu.png`, `tests\playwright_tuto.py`. Commit local `3efa349`.
- Vérifié : `python -B -m unittest discover -s tests -q` → 814 tests, OK, 1 ignoré; `python -B -m unittest playwright_tuto -q` → 7/7, 183,101 s; `node --check data\tuto.js`; `python -m pyflakes tests\playwright_tuto.py`.
- Prévisualisation Chromium visible sur `http://127.0.0.1:8732/pklab.html`, tutoriel ouvert à l’étape 1/14. Réponses HTTP 200 vérifiées pour page, deux captures et repli JSON local. Des 404 antérieurs restent dans le journal console de l’outil; requête fraîche de `pokemon_battle_data.json` vérifiée 200.
- NON testé en jeu : vraies triches/vitesse, manette physique, fenêtre pywebview et exe. Aucun exe construit.
- Maquettes comparatives sous `_3dstest\tuto_alternatives\index.html` laissées intactes.

## Étape précédente - concept 10 du site
- `site_pklab/experience-10.html`, 10e article seulement, prototype local non commité et non publié ; rendu navigateur NON vérifié.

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
- Aucun blocage connu sur la visite; la validation en jeu et dans pywebview reste hors exécution.

## Prochaine étape
- Tester la visite ouverte sur `http://127.0.0.1:8732/pklab.html` et signaler tout ajustement de contenu ou de cadrage souhaité.
