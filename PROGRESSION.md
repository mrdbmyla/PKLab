# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — agrandir les captures du concept 10
- Dans `site_pklab\experience-10.html`, la piste 10 « À l’horizon » montre désormais `assets/in-game.jpg` en image de gameplay dominante, sur toute la largeur et 80 % de la hauteur. Le décor SVG et la petite vignette ont été remplacés; alt descriptif et lien d’aide conservés.
- Les pistes 1–9, l’en-tête et le JavaScript sont déclarés inchangés par empreintes SHA-256. La maquette reste locale, hors commit, et le site public n’a pas été modifié.
- Vérifications statiques : 10 articles; capture et asset présents; alt non vide; lien d’aide présent; `node --check` OK. Impeccable : `cramped-padding` ligne 306 et advisory préexistant `repeating-stripes-gradient`.
- Suite complète : `python -B -m unittest discover -s tests -v` — 814 tests exécutés, 0 échec, 1 ignoré.
- NON vérifié : rendu navigateur, cadrage exact de la capture, responsive et interactions; prévisualisation intégrée refusée par la politique. NON testé en jeu. Aucun push/release.
- Documentation précédente : commits `243745b` et `ec2e786`.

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
- Le padding vertical signalé par Impeccable ligne 306 n’a pas été ajusté faute de rendu visuel pour évaluer son effet; l’advisory sur le motif répété est préexistant.
- Cadrage de `in-game.jpg`, responsive et interactions restent à confirmer dans une prévisualisation autorisée.

## Prochaine étape
- Lorsque la prévisualisation est autorisée, vérifier `C:\pkmn\site_pklab\experience-10.html` aux formats large et étroit, puis ajuster le cadrage de la capture si nécessaire.
