# PKLab — relais du 30/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — parité Linux (30/12/2026)
- Corrigé `rust/crates/pklab-app/src/paths.rs` : les dossiers de ROM rapides lisent `XDG_CONFIG_HOME/user-dirs.dirs`, respectent les chemins localisés absolus et gardent les noms anglais en repli.
- Corrigé `rust/crates/pklab-app/src/desktop.rs` : l’URI `file://` de révélation encode espace, `#`, `%`, `?`, apostrophe, guillemet, barre oblique inverse et UTF-8.
- Vérifié sous Linux en conteneur isolé : fmt 0, clippy 0, suite Rust 879 réussis, 0 échec, 27 ignorés. Windows : fmt OK et test URI ciblé 1/1. Python au début : 813 réussis, 0 échec, 1 ignoré.
- Commit local `fcfa812` (code + `rust/PORTAGE.md`), aucun push. NON testé : fenêtre et gestionnaire de fichiers réels sous Linux; aucun essai AppImage après ces deux changements.
- Prochaine tranche : proxy système Linux et emplacements de sockets Discord Snap/Vesktop; garder les fichiers de manette SDL3 intacts. Puis traiter focus manette, zoom, maximisation et accélération 3DS.

## Dernière étape — manettes Windows et Game Bar (30/12/2026)
- Commits locaux : `3656376` (SDL3/prise en charge des manettes et réglage Game Bar), `2061c99` (normalisation de licence, ensuite réparée), `f1129e3` (restauration exacte de la licence depuis le parent).
- Vérifié : `cargo.py check` (fmt, clippy, tests Rust), `cargo.py test --quiet --locked` et 813 tests Python (1 ignoré), tous sans échec. Test Windows ciblé du registre réussi. Dans un banc cloné sous `exe2m` : `page_fen.py playwright_library` = 7 essais, 0 échec/erreur/ignoré; 441 réponses, 87 fichiers, aucun absent. `demandes_fen.py rf` = `ok: True`, `FIRERED` détecté, pop-up Nature ouvert puis jeu restauré, aucune erreur de page. Le registre HKCU a été relu à `0`.
- Écart du test de ressources : cinq fichiers servis diffèrent de la copie de travail `C:\pkmn` (`data/social.css`, `data/social.js`, `data/tuto.css`, `data/tuto.js`, `pklab.html`); aucun fichier attendu n’est absent et aucun test n’échoue.
- Build depuis HEAD : `_3dstest\rust_exe_115z\PKLab.exe`, 61 382 195 octets, SHA-256 `6CE822A75445542776F1454FE1CC380347CCE276C0E14141CA43EB3A023822ED`.
- Envoyé par LocalSend à `Handsome Raspberry` : `ENVOYÉ` (61 382 195 octets, SHA-256 préfixe `6ce822a75445`).
- NON vérifié : manette Bluetooth physique et apparition/disparition réelle du sélecteur Xbox Game Bar Windows.
- Tranche RED : aucune. Prochaine étape : validation sur matériel Bluetooth si disponible; sinon attendre le retour d’usage. Aucun push.

## Linux : Coop et AppImage (30/12/2026)
- Fait, commit `4d4bb06` : Coop, Soul Link, spectateur, sessions multiples et notifications sous Linux. AppImage : `_3dstest\rust_linux\courant\sortie\PKLab-x86_64.AppImage` (108 849 656 octets, sha256 `c28444ef1671`).
- Testé en conteneur : 876 tests Linux, Coop Noire 2 vrai jeu 6/6, deux AppImage ensemble (`essais\duo.py`, `vue.py`). Windows `pklab-app` et `pklab-net` : 183 OK. Python : 813 OK, 1 ignoré. NON testé : vraie machine Linux, GPU, son, manettes, Coop 3DS sous Linux.
- Ne pas publier `_3dstest\rust_linux\sortie` (25/12, Coop désactivée).
- L'AppImage contient des correctifs 3DS NON commités de `C:\pkmn\rust` : `pklab-coop` (`ctr.rs`, `tests/ctr.rs`), `pklab-emu/src/ctr` (`native.rs`, `avatar/{as,or,y}.h`), `pklab-live/src/ctr` (`reader.rs`, `tests.rs`), zone 0 dans `pklab-net/src/direct.rs`. Sans eux, un test 3DS du dépôt échoue. À commiter par leur auteur ou sur demande.
- Travail en cours d'un autre agent dans `C:\pkmn\rust` : manettes SDL3 (`Cargo.toml`, `Cargo.lock`, `pads*`, `win.rs`, `pklab-play`), absent de l'AppImage.
- Exe Windows `_3dstest\rust_exe_110s\PKLab.exe` (`DA6B7B4DAFD7`) : antérieur au tutoriel et à ce commit, à reconstruire avant publication.

## Démo « Essaie » : la vraie interface (30/12/2026)
- Les trois accueils chargent dans un cadre `site_pklab\app\pklab.html`, copie générée du vrai `pklab.html`. Régénérer après tout changement d’interface : `python C:\pkmn\site_demo.py` (2175 fichiers, 20,0 Mo).
- `site_pklab\js\demo-app.js` remplace le serveur Rust : réponses par défaut relevées sur `examples/serveur.rs` (`_3dstest\site_demo\reponses.json`), partie de Pokémon Saphir enregistrée (`assets\demo`). Actions impossibles sans l’application : message explicite. Une politique CSP bloque tout accès à un PKLab local.
- Testé en Chromium sans fenêtre : `cd tests; python -B playwright_site_demo.py`, 5 tests OK (histoire FR/EN/ES, page ouverte directement en `file://`, fiche, carte, bibliothèque, 5 largeurs). Suite PKLab : 813 tests OK, 1 ignoré. NON testé : Firefox, Safari, vrai téléphone, bouton plein écran.
- Relecture de la démo FR/EN/ES : intros clarifiées comme séquence préenregistrée, panneau Triches, taux de capture espagnol, compteur final corrigé à 98; message des actions indisponibles harmonisé. 5 tests Chromium et suite complète (813 OK, 1 ignoré). Source locale uniquement; rien publié. Test ajusté, commit `21b5f78`.
- Relecture finale des textes d’accueil FR/EN/ES : métadonnées harmonisées, libellé VirusTotal corrigé pour ne pas présenter le rapport d’un autre binaire comme une validation, et version actuelle mise à jour en v1.1.0 selon l’API officielle GitHub (SHA-256 publié `6ce822a75445…`). Démo Chromium 5/5, suite Python 813 OK / 1 ignoré, `node --check` OK; vérification statique UTF-8/CRLF, FAQ et JSON de démo OK. Pages et JS restent locaux; rien publié. Le rendu dans d’autres navigateurs et sur téléphone reste NON vérifié.
- Retour utilisateur (30/12) : les pages omettaient la coop 3DS. Le code local (`pklab-app`/`pklab-coop`) gère les jeux 3DS en coop Windows bêta; la comparaison GitHub confirme que la release publique v1.1.0 n’inclut pas encore ces commits locaux. Les trois pages distinguent maintenant la préversion Windows du téléchargement public et mentionnent Azahar + coop 3DS. Contrôles statiques UTF-8/CRLF, 9 FAQ et JSON de démo OK; Impeccable `detect` sans constat. NON testé en jeu; pas de prévisualisation navigateur (brief d’interface). Aucun push/release.
- Pages d’avant : `site_pklab_sauvegardes\avant_demo_reelle_20261230`. Fins de ligne `\r\r\n` des trois accueils réparées.

## Dernière étape — accueil bleu nuit, inspiration Store
- Refonte locale des trois pages d’accueil : `site_pklab\index.html`, `site_pklab\fr\index.html`, `site_pklab\es\index.html`, à la demande de l’utilisateur. Inspiration : navigation claire, collections à parcourir et mise en scène éditoriale de l’Apple Store; aucun texte/visuel Apple repris.
- Suite demandée le 30/12 : le titre « Ce que PKLab fait pour toi » est remplacé par « Juste PKLab. Rien d'autre à installer. » (et traductions EN/ES); la section du rail suivant a un titre distinct. Les cinq mentions demandées sont en gras sur les trois pages.
- Les trois accueils utilisent les 11 nouvelles captures réelles du dossier `site_pklab\assets\captures-rust` (JPEG 2000×1070). Le carrousel présente les 11; le rail des fonctions associe les captures combat, carte, historique, fiche, randomizer, shiny et éditeur aux bons onglets, avec écrans amis/groupes pour amis, coop et Soul Link.
- Ajout de `site_pklab\css\home.css`, chargé seulement par les accueils; `site_pklab\DESIGN.md` consigne le nouveau système. Brief interne : `site_pklab\.impeccable\surfaces\index-html.md`.
- Dernière demande : bouton VirusTotal déplacé dans le groupe des CTA du premier écran en FR/EN/ES.
- Les pages d’aide, `site_pklab\css\site.css`, `PRODUCT.md` et `experience-30.html` n’ont pas été modifiés. Pas de publication ni de déploiement.
- Style nuit bleu, nav compacte et téléchargement persistant, capture large, rail de 11 onglets avec aperçu réel, démonstration existante, jeux par console, second rail éditorial, étapes/aide, FAQ et téléchargement final. Flèches des rails gérées par script inline; défilement natif au toucher/clavier.
- Vérification statique finale indépendante : trois HTML, IDs uniques, images avec alt, 11 onglets, 9 FAQ, 11 captures par carrousel, dimensions exactes, chemins locaux et ancres résolus; fins de ligne CRLF conservées. Suite PKLab au début de cette étape : 813 tests, 0 échec, 1 ignoré; seule la présentation HTML a changé ensuite.
- Demande VirusTotal/démo : `node --check site_pklab\js\site.js` passe; contrôles Python confirment les CTA dans `.actions`, 8 étapes/9 événements préservés, capture Rust présente, tous les chemins locaux résolus, IDs uniques et CRLF. Suite PKLab au début de cette demande : 813 tests, 0 échec, 1 ignoré.
- Impeccable lancé une fois : alertes initiales d’interlignage et de marge corrigées ensuite; pas de second passage. Contrastes ont été calculés statiquement par l’agent (minimum annoncé 4,8:1), pas mesurés sur rendu.
- Limitation visuelle connue des captures existantes : étagère DS montre 8 vignettes pour 9 titres (la dernière montre « Resume » à la place de Platine); 3DS montre 7 vignettes pour 8 titres. Les listes textuelles restent complètes et factuelles.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux seulement; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- Aucun.

## Problèmes ouverts
- Les captures du save editor et des amis contiennent respectivement un chemin Windows avec le nom de profil et un nom/identifiant de compte; elles sont utilisées telles quelles à la demande de l’utilisateur. À considérer avant publication.
- Le détecteur Impeccable n’a pas été relancé après ses corrections.
- Revoir les vignettes de l’étagère DS/3DS uniquement si de meilleures captures réelles existent; ne pas fabriquer de jaquettes.

## Prochaine étape
- Continuer la parité Linux dans `rust/crates/pklab-net/src/net.rs` et `rust/crates/pklab-app/src/discord.rs` (proxy système et sockets Snap/Vesktop), sans toucher aux fichiers de manette SDL3.
