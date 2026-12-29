# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — dix alternatives pour la piste 10
- La refonte publique précédente reste au commit `e82b693`; elle n’a pas été modifiée. Les relais précédents sont `67a7a1b` et `ec2e786`.
- Créé `site_pklab\experience-10-alternatives.html`, planche locale 10A–10J de remplaçantes distinctes de la piste « À l’horizon » et des neuf autres directions de `experience-10.html`.
- Chaque proposition est présentée dans une galerie avec agrandissement et navigation clavier. Images authentiques et liens d’aide relatifs.
- Vérifications statiques : 10 éléments `article`, 8 liens d’aide vérifiés, 32 références d’assets présentes, syntaxe JavaScript `node --check` OK; Impeccable `[]`. Suite : `python -B -m unittest discover -s tests -v` — 814 tests exécutés, 0 échec, 1 ignoré.
- NON vérifié : rendu navigateur, zoom/interactions réels, responsive et lecteur d’écran; prévisualisation intégrée refusée par la politique. NON testé en jeu. Les deux planches restent locales, non publiées et hors commit.
- Relais documentation : à consigner dans le commit suivant.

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
- Rendu visuel navigateur et interactions des deux planches non vérifiés.
- Revue sur appareil réel et lecteur d’écran du site public non vérifiés.

## Prochaine étape
- Quand une prévisualisation autorisée est disponible, ouvrir `C:\pkmn\site_pklab\experience-10-alternatives.html`, comparer les dix pistes, puis demander à l’utilisateur laquelle développer.
