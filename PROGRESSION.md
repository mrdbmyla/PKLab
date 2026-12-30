# PKLab — relais du 30/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — accueil bleu nuit, inspiration Store
- Refonte locale des trois pages d’accueil : `site_pklab\index.html`, `site_pklab\fr\index.html`, `site_pklab\es\index.html`, à la demande de l’utilisateur. Inspiration : navigation claire, collections à parcourir et mise en scène éditoriale de l’Apple Store; aucun texte/visuel Apple repris.
- Suite demandée le 30/12 : le titre « Ce que PKLab fait pour toi » est remplacé par « Juste PKLab. Rien d'autre à installer. » (et traductions EN/ES); la section du rail suivant a un titre distinct. Les cinq mentions demandées sont en gras sur les trois pages.
- Le carrousel d’accueil utilise maintenant les trois captures réelles de l’interface Rust déjà présentes dans `site_pklab\assets` (welcome, bibliothèque, liste de jeux; fichiers `current-*.jpg`, datés du 28/12/2026). Les anciennes captures spécifiques aux fonctions restent faute d’équivalents récents vérifiés; elles ne sont pas présentées comme nouvelles.
- Ajout de `site_pklab\css\home.css`, chargé seulement par les accueils; `site_pklab\DESIGN.md` consigne le nouveau système. Brief interne : `site_pklab\.impeccable\surfaces\index-html.md`.
- Les pages d’aide, `site_pklab\css\site.css`, `site_pklab\js\site.js`, `PRODUCT.md` et `experience-30.html` n’ont pas été modifiés. Pas de publication ni de déploiement.
- Style nuit bleu, nav compacte et téléchargement persistant, capture large, rail de 11 onglets avec aperçu réel, démonstration existante, jeux par console, second rail éditorial, étapes/aide, FAQ et téléchargement final. Flèches des rails gérées par script inline; défilement natif au toucher/clavier.
- Vérification statique finale indépendante : 3 HTML, IDs uniques, 30 images chacune avec attribut alt, 11 onglets, 9 FAQ, chemins locaux et ancres résolus; script inline parsé par Node. Après la demande Rust : titre exact, cinq mentions fortes, trois nouvelles captures et liens/ancres locaux revérifiés. Suite PKLab avant changement : 813 tests, 0 échec, 1 ignoré.
- Impeccable lancé une fois : alertes initiales d’interlignage et de marge corrigées ensuite; pas de second passage. Contrastes ont été calculés statiquement par l’agent (minimum annoncé 4,8:1), pas mesurés sur rendu.
- Aucun aperçu navigateur/serveur lancé. Aspect, responsive, cadrage, comportement visuel des rails et interactions navigateur : NON vérifiés.
- Limitation visuelle connue des captures existantes : étagère DS montre 8 vignettes pour 9 titres (la dernière montre « Resume » à la place de Platine); 3DS montre 7 vignettes pour 8 titres. Les listes textuelles restent complètes et factuelles.

## Tranche en cours — nouvelles captures d’écran
- L’utilisateur a fourni 11 captures via le chat (bibliothèque, éditeur de sauvegarde, randomizer, probabilités shiny, réparateur de sauvegarde, amis, combat, carte, fiche Pokémon, historique et contrôles).
- Les images sont visibles dans le fil, mais aucun fichier `pasted-image-*.png` n’existe dans `C:\pkmn`, `%TEMP%\opencode` ou `D:\pklab_cache`; `read` ne peut pas ouvrir l’attachement par son nom. Donc aucun HTML ni asset du site n’a été modifié pour cette demande et aucune référence cassée n’a été créée.
- Suite lancée au début de cette étape : 813 tests, 0 échec, 1 ignoré.
- Reprise nécessaire : demander un chemin local accessible, ou que l’utilisateur place les 11 originaux dans `C:\pkmn\site_pklab\assets\captures-rust` avec des noms stables. Les associer alors aux sections/images FR/EN/ES, valider chemins/alt/ancres. Ne pas reconstruire ni compresser les screenshots à partir de leur aperçu dans le chat.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux seulement; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- Aucun.

## Problèmes ouverts
- Rendu visuel, responsive et interactions non vérifiés, conformément à l’interdiction d’aperçu local; les captures des fonctions non équivalentes restent anciennes.
- Les 11 nouvelles captures annoncées dans le chat sont NON importées : leurs octets ne sont pas exposés comme fichiers locaux par les outils de cette session.
- Le détecteur Impeccable n’a pas été relancé après ses corrections.
- Revoir les vignettes de l’étagère DS/3DS uniquement si de meilleures captures réelles existent; ne pas fabriquer de jaquettes.

## Prochaine étape
- Reprendre la tranche « nouvelles captures d’écran » dès que les images sont disponibles dans un chemin local; sinon demander l’emplacement ou un transfert en fichiers accessibles.
