# PKLab — 30/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — planche de 30 maquettes du site
- Créé `C:\pkmn\site_pklab\experience-30.html`, nouvelle planche locale séparée des pages publiques et planches précédentes. 30 pistes avec compositions, copy et usages différents; zoom/modal, navigation clavier et interactions de démonstration.
- Inspirations visuelles vérifiées : Pokémon TCG Pocket, HOME, Sleep, GO, Legends: Z-A, Zelda TOTK, Mario Wonder, Silksong, Tomb Raider/Awwwards, Hellboy: Web of Wyrd et Den of Wolves. Principes réinterprétés, aucune composition ou identité copiée.
- Contrôle final indépendant : 30 noms uniques; 67 images avec alt; 20 fichiers image locaux existants; 43 liens locaux/fragments résolus; IDs uniques; script JS syntaxiquement valide. Test de cohérence : aucun raccourci Ctrl+K inventé.
- Impeccable exécuté une fois par le sous-agent : avertissements de contraste et de couleur corrigés ensuite; restent deux alertes de marge serrée aux pistes 10 et 20. Aucun second passage.
- Suite standard après correction : `python -B -m unittest discover -s tests -q` — 813 tests, 0 échec, 1 ignoré.
- `site_pklab` est hors du dépôt Git; aucune page publique modifiée, aucune publication, aucun commit de maquette. Docs/knowledge commit local : `8a7e855`.

## Testé / NON testé
- Testé statiquement : quantités, noms, alts, fichiers d’images, liens et fragments; syntaxe JavaScript; suite complète.
- NON vérifié : rendu navigateur, cadrage des captures, responsive réel et interactions au clavier/pointeur. L’aperçu local reste interdit; aucun contournement par serveur ou URL temporaire.
- NON testé en jeu : la maquette ne change pas le logiciel.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux seulement; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- Aucun pour cette étape.

## Problèmes ouverts
- Le rendu et les interactions restent non confirmés visuellement.
- Deux alertes Impeccable de marge serrée subsistent dans la planche.

## Prochaine étape
- Ouvrir `site_pklab\experience-30.html` dans un aperçu local autorisé, puis vérifier les formats large et étroit et les interactions; ne pas modifier ni publier le site avant cette revue.
