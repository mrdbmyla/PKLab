<img width="130" height="120" alt="PKLab" src="https://github.com/user-attachments/assets/3f519223-4539-4050-92d5-a4a1bffdd908" />

# PKLab

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](../LICENSE)

[English](../README.md) / Français / [Español](README-es.md)

PKLab est un compagnon pour les jeux Pokémon (Gen 2 à 7 : Game Boy Color, GBA, DS et 3DS). Il lance lui-même ton jeu, avec son émulation intégrée, et affiche en direct ton équipe, l'adversaire, les faiblesses, les stats et les attaques. Il inclut aussi la coop, un randomizer avec un mode Hardcore, un éditeur et un réparateur de sauvegarde, un outil de chance de shiny et un réglage de la vitesse du jeu. PKLab est écrit en Rust.

Téléchargement : [PKLab pour Windows](https://github.com/mrdbmyla/PKLab/releases/latest) → `PKLab.exe` (aucune installation, aucun émulateur séparé). Les ROM ne sont pas fournies. Sur Linux (x86_64), télécharge `PKLab-x86_64.AppImage` dans la [version 1.1.0](https://github.com/mrdbmyla/PKLab/releases/tag/v1.1.0) : elle a les mêmes fonctions. Sur Mac (bêta, macOS 13.3 ou plus récent, puce Apple et Intel), télécharge `PKLab-macos.zip` dans la même version. Apple n'a pas vérifié l'application : la première fois, ouvre-la depuis Réglages Système > Confidentialité et sécurité > « Ouvrir quand même ».

## Captures d'écran

<img src="../docs/assets/captures-rust/pasted-image-7.jpg" alt="Combat en direct : ton équipe, l'adversaire, les faiblesses et les triches autour du jeu" width="100%"><br>Combat en direct : ton équipe, l'adversaire, les faiblesses et les triches autour du jeu

| | | |
|---|---|---|
| <img src="../docs/assets/captures-rust/pasted-image-10.jpg" alt="Historique des combats" width="100%"><br>Historique des combats | <img src="../docs/assets/captures-rust/pasted-image-8.jpg" alt="Carte et rencontres de la zone" width="100%"><br>Carte et rencontres de la zone | <img src="../docs/assets/captures-rust/pasted-image-9.jpg" alt="Fiche d'un Pokémon" width="100%"><br>Fiche d'un Pokémon |
| <img src="../docs/assets/captures-rust/pasted-image-2.jpg" alt="Randomizer &amp; Hardcore" width="100%"><br>Randomizer & Hardcore | <img src="../docs/assets/captures-rust/pasted-image-3.jpg" alt="Chance de shiny" width="100%"><br>Chance de shiny | <img src="../docs/assets/captures-rust/pasted-image-5.jpg" alt="Réparateur de sauvegarde" width="100%"><br>Réparateur de sauvegarde |
| <img src="../docs/assets/captures-rust/pasted-image-11.jpg" alt="Commandes et écrans" width="100%"><br>Commandes et écrans |  |  |

## Licence

Ce dépôt contient le code source de PKLab. Chacun peut vérifier ce que fait le programme (pas de virus, pas de télémétrie, et les seules données envoyées sont listées plus bas).
PKLab est un logiciel libre : © 2026 Mourad, publié sous la **licence publique générale GNU v3.0** (GPL-3.0, voir [LICENSE](../LICENSE)). Tu peux l'utiliser, l'étudier, le modifier et le partager ; toute version distribuée, modifiée ou non, doit rester sous GPL-3.0 avec son code source. Les images et noms des jeux et des Pokémon appartiennent à Nintendo / The Pokémon Company et ne sont pas couverts par cette licence.

Ce que fait le programme, en bref :
- serveur local sur `127.0.0.1:8731` uniquement (inaccessible depuis le réseau) ;
- lancement des jeux dans PKLab, avec des cœurs intégrés, et lecture de la mémoire du jeu pour afficher ton équipe. Aucun émulateur externe n'est lancé ni téléchargé ;
- si Discord est ouvert, PKLab y indique que tu l'utilises, avec un lien vers son site et rien sur ta partie ;
- téléchargements sur Internet (rien sur toi n'est envoyé) :
  - l'API GitHub de ce dépôt, pour les mises à jour (`rust/crates/pklab-update`) ; les fichiers téléchargés sont vérifiés par leur sha256 ;
  - `raw.githubusercontent.com/pret/…` : données publiques des cartes (`rust/crates/pklab-live`), gardées en cache ;
  - `raw.githubusercontent.com/PokeAPI/sprites` : images de secours des Pokémon ;
- Amis, messages et coop (facultatif, désactivé tant que tu ne choisis pas de pseudo dans le volet Amis) :
  - PKLab crée alors une identité aléatoire sur ce PC et l'enregistre auprès du relais PKLab (`https://social.pklab.fr`, `rust/crates/pklab-net`, code du serveur dans `rust/crates/pklab-relay`). Ni e-mail, ni mot de passe, ni compte externe ;
  - envoyé au relais : ton pseudo, le jeu en cours, les messages que tu écris, les demandes d'ami, blocages et signalements ; ton équipe seulement si tu actives son partage ; ta progression (captures, chromatiques, dresseurs, badges, compteurs Nuzlocke) seulement si tu actives son partage avec tes amis ou la communauté ;
  - pendant une coop ou un Soul Link : positions, dialogues, combats et Pokémon échangés partent vers tes partenaires, directement entre PC quand c'est possible (ton adresse IP leur est alors visible ; PKLab demande ton adresse publique à `stun.cloudflare.com`), sinon par le relais. Les sauvegardes restent sur ton PC ;
  - le relais efface les messages et signalements après 180 jours, et oublie ton jeu et ton équipe après 24 heures d'inactivité ;
  - « Supprimer mon compte Amis » dans le volet Amis efface du relais ton profil, tes amis, tes messages, ta progression et tes sessions de coop, ainsi que le fichier d'identité sur ton PC ;
- rapports d'erreur (facultatifs, désactivés par défaut) : envoyés au relais PKLab seulement si tu les actives, et ils demandent un profil Amis ;
- aucune télémétrie, aucune publicité, aucune donnée vendue.

## Contenu

| Chemin | Rôle |
|---|---|
| `rust/crates/pklab-app` | fenêtre, serveur HTTP local, bibliothèque, outils |
| `rust/crates/pklab-play` | partie en cours : session, vitesse, états rapides, chasse shiny ×4 |
| `rust/crates/pklab-emu` | couche commune aux cœurs d'émulation |
| `rust/crates/pklab-live` | lecture du jeu lancé : équipe, combats, cartes, rencontres |
| `rust/crates/pklab-coop` | coop : partenaires sur la carte, dialogues, échanges |
| `rust/crates/pklab-net` | Amis, messages et liaisons directes entre PC |
| `rust/crates/pklab-relay` | serveur relais |
| `rust/crates/pklab-rom` | randomizer, mode Hardcore, chance de shiny, recherche des ROM |
| `rust/crates/pklab-save` | éditeur et réparateur de sauvegarde |
| `rust/crates/pklab-update` | mises à jour et assemblage de l'exe |
| `rust/crates/pklab-data`, `rust/crates/pklab-wire` | données et formats partagés |
| `rust/vendor/` | cœurs d'émulation, modifiés pour PKLab (voir chaque `MODIFICATIONS.md`) |
| `pklab.html`, `data/` | interface et données |
| `app/`, `mgba_gen2_bridge.lua`, `mgba_gen3_bridge.lua` | ancienne version Python, gardée comme référence et pour ses tests |
| `docs/` | site web |

## Construire l'exe soi-même

Prérequis : Windows, Rust 1.100.1 (`x86_64-pc-windows-gnu`), et une chaîne MinGW-w64 avec CMake dans le `PATH`.

```bash
cd rust
cargo build --release --locked -p pklab-app -p pklab-update
```

On obtient `rust/target/release/PKLab.exe`, qui ne contient pas encore l'interface ni les données. Pour le lancer tel quel, mets dans `PKLAB_RES_DIR` le chemin de la racine du dépôt.

Pour obtenir un seul fichier, `pklab-livraison` y ajoute les ressources. `WebView2Loader.dll` (x64) sort de la compilation, dans le dossier de `webview2-com-sys` :

```bash
target/release/pklab-livraison exe target/release/PKLab.exe <WebView2Loader.dll> .. 1.1.0 PKLab-complet.exe
```

Les images des jeux et des Pokémon (`boxart/`, `data/sprites/` et d'autres) ne sont **pas** dans ce dépôt : elles appartiennent à Nintendo / The Pokémon Company et ne sont pas couvertes par la GPL. Sans elles, il manque des images, et le résultat n'est pas identique au `PKLab.exe` publié.

Pour lancer les tests : `cargo test --locked -- --test-threads=1` dans `rust/`.

## Cœurs d'émulation

| Consoles | Cœur | Licence |
|---|---|---|
| Game Boy Color, GBA | [rgba](https://github.com/portlandhodl/rgba), d'après [mGBA](https://mgba.io) | MPL-2.0 |
| Nintendo DS | [dust](https://github.com/kelpsyberry/dust) | GPL-3.0 |
| Nintendo 3DS | [zakuro](https://github.com/fearkov/zakuro) | MIT |

Leur code source modifié est dans `rust/vendor/`.

## Mentions

Pokémon et tous les noms associés sont des marques de Nintendo, Game Freak et The Pokémon Company. PKLab n'est ni affilié ni approuvé par eux.
