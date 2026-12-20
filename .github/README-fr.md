<img width="130" height="120" alt="PKLab" src="https://github.com/user-attachments/assets/3f519223-4539-4050-92d5-a4a1bffdd908" />

# PKLab

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](../LICENSE)

[English](../README.md) / Français / [Español](README-es.md)

PKLab est un compagnon pour les jeux Pokémon (Gen 2 à 7 : Game Boy Color, GBA, DS et 3DS) joués sur émulateur. Il lit ton équipe et l'adversaire en direct dans la mémoire de l'émulateur et affiche les faiblesses, les stats et les attaques. Il inclut aussi un randomizer, un éditeur de sauvegarde et un outil de chance de shiny (Gen 2 à 7), ainsi qu'un curseur de vitesse du jeu.

Téléchargement : [Releases](https://github.com/mrdbmyla/PKLab/releases) → `PKLab.exe` (aucune installation). Les ROM ne sont pas fournies.

## Captures d'écran

<img src="screenshots/in-game.png" alt="Combat en direct : ton équipe, l'adversaire, les faiblesses et les triches à côté du jeu" width="100%"><br>Combat en direct : ton équipe, l'adversaire, les faiblesses et les triches à côté du jeu

| | | |
|---|---|---|
| <img src="screenshots/battle-history.png" alt="Historique des combats" width="100%"><br>Historique des combats | <img src="screenshots/library.png" alt="Bibliothèque de jeux" width="100%"><br>Bibliothèque de jeux | <img src="screenshots/map.png" alt="Carte et rencontres de la zone" width="100%"><br>Carte et rencontres de la zone |
| <img src="screenshots/info-sheet.png" alt="Fiche d'un Pokémon" width="100%"><br>Fiche d'un Pokémon | <img src="screenshots/cheats.png" alt="Triches" width="100%"><br>Triches | <img src="screenshots/randomizer.png" alt="Randomizer" width="100%"><br>Randomizer |
| <img src="screenshots/save-editor.png" alt="Éditeur de sauvegarde" width="100%"><br>Éditeur de sauvegarde | <img src="screenshots/save-editor-pokedex.png" alt="Éditeur : Pokédex" width="100%"><br>Éditeur : Pokédex | <img src="screenshots/shiny-odds.png" alt="Chance de shiny" width="100%"><br>Chance de shiny |

## Licence

Ce dépôt contient le code source exact qui sert à construire `PKLab.exe`. Chacun peut vérifier ce que fait le programme (pas de virus, pas de télémétrie, et les seules données envoyées sont listées plus bas).
PKLab est un logiciel libre : © 2026 Mourad, publié sous la **licence publique générale GNU v3.0** (GPL-3.0, voir [LICENSE](../LICENSE)). Tu peux l'utiliser, l'étudier, le modifier et le partager ; toute version distribuée, modifiée ou non, doit rester sous GPL-3.0 avec son code source. Les images et noms des jeux et des Pokémon appartiennent à Nintendo / The Pokémon Company et ne sont pas couverts par cette licence.

Ce que fait le programme, en bref :
- serveur local sur `127.0.0.1:8731` uniquement (inaccessible depuis le réseau) ;
- lecture de la mémoire de mGBA / melonDS (`pymem`) pour afficher ton équipe ;
- 3DS : dialogue avec l'émulateur Azahar par son interface RPC locale (port UDP 45987 sur ce PC, `app/azahar_reader.py`) ; pour les triches de Soleil / Lune / Ultra-Soleil / Ultra-Lune, écriture aussi dans la mémoire du processus Azahar (`WriteProcessMemory` de Windows). Azahar écoute sur toutes les interfaces réseau, Windows peut donc demander l'accès réseau la première fois : tu peux refuser, PKLab n'a besoin que de la connexion locale ;
- téléchargements sur Internet (rien sur toi n'est envoyé) :
  - l'API GitHub de ce dépôt, pour les mises à jour (`app/updater.py`) ; les fichiers téléchargés sont vérifiés par leur sha256 ;
  - `raw.githubusercontent.com/pret/…` : données publiques des cartes (`app/gen3_maps.py`, `app/gen4_maps.py`), gardées en cache ;
  - `raw.githubusercontent.com/PokeAPI/sprites` : images de secours des Pokémon ;
  - `github.com/azahar-emu/azahar/releases` : Azahar 2126.2 officiel pour Windows, téléchargé seulement la première fois que tu lances un jeu 3DS, et vérifié par son sha256 (`app/azahar_setup.py`) ;
  - Google Fonts : la police de l'interface ;
- Amis, messages et coop (facultatif, désactivé tant que tu ne choisis pas de pseudo dans le volet Amis) :
  - PKLab crée alors une identité aléatoire sur ce PC et l'enregistre auprès du relais PKLab (`https://social.pklab.fr`, `app/social_client.py`, code du serveur dans `app/social_relay.py`). Ni e-mail, ni mot de passe, ni compte externe ;
  - envoyé au relais : ton pseudo, le jeu en cours, les messages que tu écris, les demandes d'ami, blocages et signalements ; ton équipe seulement si tu actives son partage ; ta progression (captures, chromatiques, dresseurs, badges, compteurs Nuzlocke) seulement si tu actives son partage avec tes amis ou la communauté ;
  - pendant une coop ou un Soul Link : positions, dialogues, combats et Pokémon échangés partent vers tes partenaires, directement entre PC quand c'est possible (ton adresse IP leur est alors visible ; PKLab demande ton adresse publique à `stun.cloudflare.com`), sinon par le relais. Les sauvegardes restent sur ton PC ;
  - le relais efface les messages et signalements après 180 jours, et oublie ton jeu et ton équipe après 24 heures d'inactivité ;
  - « Supprimer mon compte Amis » dans le volet Amis efface du relais ton profil, tes amis, tes messages, ta progression et tes sessions de coop, ainsi que le fichier d'identité sur ton PC ;
- aucune télémétrie, aucune publicité, aucune donnée vendue.

## Contenu

| Chemin | Rôle |
|---|---|
| `app/app.py` | boucle de lecture, serveur HTTP local, fenêtre (pywebview) |
| `app/nds_reader.py`, `app/games.py` | lecture des jeux DS (Gen 4/5) dans melonDS |
| `mgba_gen2_bridge.lua` | script lancé dans mGBA pour les jeux GBC (Gen 2 : Or, Argent, Cristal) |
| `mgba_gen3_bridge.lua` | script lancé dans mGBA pour les jeux GBA (Gen 3) |
| `app/azahar_reader.py`, `app/azahar_setup.py` | lecture des jeux 3DS (Gen 6/7) dans Azahar, et téléchargement d'Azahar |
| `app/ctr_rom.py`, `app/ctr_maps.py` | lecture des fichiers ROM 3DS (zones, rencontres, cartes de région) |
| `app/engine.py` | décodage des Pokémon et calcul des faiblesses |
| `app/randomizer*.py`, `app/save_editor.py`, `app/save_gen2.py`, `app/save_gen6.py`, `app/save_gen7.py`, `app/memecrypto.py`, `app/shiny_patch.py` | outils |
| `app/updater.py` | mises à jour |
| `app/rom_finder.py` | recherche des ROM sur le PC (lit seulement l'en-tête des fichiers) |
| `pklab.html`, `data/` | interface et données |
| `app/PKLab.spec` | recette PyInstaller |

## Construire l'exe soi-même (pour vérifier)

Prérequis : Windows, Python 3.11, PyInstaller 6.

```bash
pip install -r app/requirements.txt pyinstaller
```

Les éléments suivants ne sont **pas** dans ce dépôt et doivent être ajoutés à la main avant la construction :
- `app/mgba_bundle/mGBA.exe` : [mGBA 0.11](https://mgba.io/downloads.html) officiel pour Windows (licence MPL-2.0, [code source](https://github.com/mgba-emu/mgba)) ;
- `app/melonds_bundle/melonDS.exe` : [melonDS 1.1](https://melonds.kuribo64.net/downloads.php) officiel pour Windows (licence GPL-3.0, [code source](https://github.com/melonDS-emu/melonDS)) ;
- Azahar (3DS) n'est **pas** dans `PKLab.exe` : PKLab le télécharge lui-même (voir plus haut), [version officielle](https://github.com/azahar-emu/azahar/releases) (licence GPL-2.0, [code source](https://github.com/azahar-emu/azahar)) ;
- `boxart/` et `data/sprites/` : images des jeux et des Pokémon (propriété de Nintendo / The Pokémon Company, non redistribuées ici et non couvertes par la GPL).

Puis :

```bash
cd app
pyinstaller PKLab.spec --noconfirm
```

L'exe est créé dans `app/dist/PKLab.exe`.

Les émulateurs fournis dans `PKLab.exe` sont les versions officielles, non modifiées, des projets ci-dessus ; leur code source est disponible aux liens indiqués.

## Mentions

Pokémon et tous les noms associés sont des marques de Nintendo, Game Freak et The Pokémon Company. PKLab n'est ni affilié ni approuvé par eux.
