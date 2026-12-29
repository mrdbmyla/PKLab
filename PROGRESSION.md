# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape - cadrage des spots (29/12)
- Suite au retour utilisateur, le spot « Triches » couvre le panneau complet; le spot « Touches et manette » cible les boutons d’état rapide près de « Créer un état rapide ». Le texte FR/EN/ES décrit maintenant cette zone. Commit local `597fbe6` (après `3efa349`).
- Modifiés : `data\tuto.js`, `tests\playwright_tuto.py`.
- Vérifié : `python -B -m unittest discover -s tests -q` → 814 tests, OK, 1 ignoré; `python -B -m unittest playwright_tuto -q` → 8/8, 185,049 s; test ciblé des deux spots 1/1; `node --check data\tuto.js`; `python -m pyflakes tests\playwright_tuto.py`.
- Prévisualisation Chromium visible sur `http://127.0.0.1:8732/pklab.html`, étape « Touches et manette » ouverte. Visuellement, le spot entoure bien « Créer un état rapide » et « Charger l’état rapide »; sur « Triches », il encadre le panneau complet. Aucune action du jeu n’est déclenchée.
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
- Aucun blocage connu sur les spots; la validation en jeu et dans pywebview reste hors exécution.

## Prochaine étape
- Vérifier le cadrage mis à jour sur `http://127.0.0.1:8732/pklab.html` et indiquer si une autre zone précise est visée par « Touches ».
