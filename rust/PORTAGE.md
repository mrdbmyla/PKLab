# Portage de PKLab en Rust

Mission : `C:\pkmn\PROMPT_RUST.md`. États possibles : à faire, porté, vérifié, abandonné (avec raison).

## Référence Python (24/12/2026)
`python -B -m unittest discover -s tests` : 796 tests OK, 1 ignoré, 317 s. Dépôt propre à ab51f2f.

## Outils
- Rust 1.100.1 stable, hôte `x86_64-pc-windows-gnu` (rustup, empreinte vérifiée). Pas de compilateur Microsoft ni de droits administrateur sur ce PC.
- WinLibs GCC 16.2.0 MSVCRT (winget, portée utilisateur) : `dlltool`, `gcc`, `gdb`.
- `target` hors du dépôt : `CARGO_TARGET_DIR=C:\pkmn\_3dstest\rust_target\<nom>`.

## Étape 0 : cœurs d'émulation

| Console | Candidat | Résultat | Décision |
|---|---|---|---|
| GBA | `portlandhodl/rgba` 7fcca2e (MPL-2.0) + correctif | 5 jeux FR sur 5 : vraie sauvegarde chargée, équipe lue en RAM (sommes justes), images correctes, 755 à 1 893 i/s, quatre instances sans perte | Retenu, voir la porte de validation |
| GB/GBC | `portlandhodl/rgba` 7fcca2e + correctif | Or, Argent, Cristal FR : équipe lue en RAM, 2 216 à 2 797 i/s, quatre instances | Retenu, voir la porte de validation |
| GBA | `michelhe/rustboyadvance-ng` 1f159f5 (MIT) | 5 jeux FR sur 5, 239 à 323 i/s | Écarté, voir la porte de validation |
| DS | `kelpsyberry/dust` 76d79f2 (GPL-3.0) | 5 jeux FR sur 5, 185 à 254 i/s | Retenu et intégré (`rust/vendor/dust`, `pklab-emu`), porte passée avec réserves |
| DS | `LouisMareau/pipit` 144598e (MIT) | 3 jeux sur 5, image fausse | Écarté |
| 3DS | `fearkov/zakuro` 14e5786 (MIT) + exécution par lots + JIT cranelift | 4 jeux sur 4, 248 à 265 i/s x1 | Retenu, porte passée avec réserves, à intégrer |

### Correctif rgba
Défaut d'origine : `Gb::schedule`, `Gb::with_timing` et leurs équivalents GBA recopient dans `cpu.next_event` une valeur périmée de `Timing::next_event` (i32::MAX après un passage d'événements). Le GBC se bloque dès le démarrage d'Or, d'Argent et de Cristal. mGBA partage un seul pointeur et n'a pas ce défaut.
Correction : `timing.set_next_event(self.cpu.next_event)` avant chaque `schedule` et `with_timing`. Copie corrigée : `_3dstest\rust_proto\rgba_fix`. Tests d'origine toujours OK.
Écarté avant de trouver : file perdue pendant `mem::take`, boucle HDMA. Preuve obtenue avec `gdb -p` : `timer_event` recevait un retard de 2 147 472 905 cycles.

### Licences
- `fearkov/3dsrecomp` (recompilateur de Zakuro) n'a aucun fichier de licence au 24/12/2026 (ses `Cargo.toml` déclarent MIT) : ne pas l'intégrer ni le distribuer tel quel. Zakuro dépend de sa caisse `recomp-abi`.
- azahar-emu/azahar#2667 (tas 3DS non exposé en libretro) est toujours ouvert au 24/12/2026.

### Porte de validation GBA/GB (24/12/2026), décision : `rgba` corrigé
Copie intégrée : `rust/vendor/rgba`, corrections listées dans `MODIFICATIONS.md`. Interface commune : caisse `pklab-emu`.

| Contrôle | Résultat |
|---|---|
| États mGBA `.ss1` relus | 16 sur 16 (8 jeux FR, carte et combat) |
| Mêmes touches pendant 1 800 images, comparé à mGBA | Or, Argent, Cristal, Émeraude, Rouge Feu, Vert Feuille : images de contrôle identiques au pixel, carte et combat (25/12 ; le combat d'Émeraude ne l'était pas avant les corrections 12 à 15 de `vendor/rgba/MODIFICATIONS.md`). Rubis et Saphir : cohérents, mais le hasard diverge ; pourtant une image entière de Rubis en combat (47 156 instructions) est identique à mGBA, cycles compris (`pas2.py`), et pas à pas = image entière sur 300 images. Cause probable, NON prouvée : le banc charge l'état pendant la fin d'image de mGBA |
| Sauvegarde depuis le jeu, `.sav` comparé à celui de mGBA | Émeraude, Rouge Feu, Vert Feuille : identiques à l'octet. Rubis 7 octets, Saphir 12. 2G (25/12) : à sauvegarde de départ égale, seuls le compteur de temps de jeu (quelques images) et ses sommes de contrôle diffèrent |
| État rapide et sauvegarde (25/12) | mGBA range la sauvegarde dans l'état et la remet au chargement ; Rust l'ignorait : boîte 2G active perdue ou partie 3G périmée après chargement puis sauvegarde. Corrigé : états PKLab et mGBA, `.sav` modifié seulement quand le jeu écrit. `state_roms.rs` sur Or, Argent, Cristal, Émeraude, Rouge Feu : échoue sans, passe avec. Vraie fenêtre, Émeraude et Or (`etats_fen.py`) : état, sauvegarde, recharge, sauvegarde ; `.sav` inchangé à la recharge, sommes justes ensuite. Anciens états Rust d'essai : lus, sans cette protection |
| ROMs entièrement randomisées (réglage `tout1`, graine 4242), mêmes touches | 8 jeux sur 8 jouables, carte et combat. Or, Argent, Cristal : images et RAM identiques à mGBA à 300 et 1 800 images. Rouge Feu et Émeraude : identiques à 300 images, écarts en combat à 1 800 (dans Émeraude, le Pokémon sauvage suivant diffère). Rubis et Saphir : même décalage que sans hasard |
| `.sav` écrits par `rgba`, relus | diagnostic Python de PKLab : `ok` sur 8 ; mGBA relancé à froid avec ces fichiers : 8 parties sur 8 rouvertes (`sortie_relecture/planche.png`) |
| ROMs de test GBA | mêmes valeurs que mGBA sur les 13 |
| Son GBA (25/12) | Rubis en combat, une image entière : quatre canaux, files et échantillons numériques identiques à mGBA à chaque instruction relevée. Mélange final NON comparé (absent des états mGBA) ; GB NON comparé ; NON écouté |
| Routes de la page (25/12) | les 75 adresses `/api/` appelées ont une réponse ; deux répondaient toujours « échec » : `/api/rom-fiche` (la fiche d'un jeu randomisé montrait les données d'origine) et `/api/attention` (clignotement à un shiny). Corrigées, test `a_randomized_game_shows_its_own_cards_and_a_shiny_calls_the_player`. `/api/embedded-menu-command` reste sans effet : plus de menu d'émulateur |
| Linux (30/12) | AppImage 104 Mo (`packaging/appimage.sh`, refuse de construire si une ressource manque), essayée en conteneurs et rendu logiciel seulement. Coop, Soul Link, spectateur, sessions multiples et notifications actifs. Les 882 tests verts précédents couvrent chemins XDG localisés, URI de révélation encodée, proxy manuel GNOME et sockets Discord Snap/Vesktop ; maximisation initiale demandée pour Linux, et zoom ajouté via Ctrl+plus/moins/0 et Ctrl+molette (50–200 %, persistant); tests Linux unitaires et Playwright. Coop Noire 2 vrai jeu 6/6 ; deux AppImage ensemble avec relais local : trois sessions, menu d'échange affiché des deux côtés. L'optimisation Windows de sélection des cœurs rapides et power-throttling reste volontairement non portée : Linux n'offre pas ici de réglage processus équivalent, `sched_setaffinity` est par thread et limité par les cgroups; le planificateur Linux conserve ses choix. Essais du 25/12, version précédente : Ubuntu 24.04 vierge, Or, Émeraude, Platine, Soleil, chasse x4, Wayland, mise à jour avec retour arrière. NON testé : vraie machine Linux, zoom/maximisation dans WebKitGTK réel ou Wayland, proxy GSettings/PAC/authentifié en session réelle, KDE, carte graphique, son, manettes, Coop 3DS. Le test d'intégration `ctr::a_3ds_soul_link_lives_through_a_hunt_and_a_return` passe seul et dans `pklab-app --test coop`, mais échoue par intermittence au lancement du workspace complet; cause non déterminée. Essais : `_3dstest/rust_linux/essais/duo.py`, `vue.py` |
| Heure en jeu (25/12) | Or, même `.sav` : « Vendredi 7:19 » dans PKLab Rust comme dans mGBA (`horloge_fen.py`). Soleil : 25/12/2026 11:26, l'heure du PC. NON vu : Cristal, Rubis, Saphir, Émeraude ; DS relue par le banc, sauvegardes d'essai sans Pokémontre |
| ROMs de test GB | chaque échec mooneye de `rgba` échoue aussi sous mGBA, sauf `mgb_oam_dma_halt_sprites`, sans verdict des deux côtés ; mGBA choisit seul le modèle, donc les verdicts CGB forcés ne sont pas comparés. blargg `03` et `06` : même texte tronqué que mGBA ; `dmg_sound` (n° 10) et `oam_bug` (2, 4, 5, 7, 8) : mêmes échecs et mêmes codes que mGBA après 3 000 images (`mgba_blargg.py`) |

`michelhe/rustboyadvance-ng` 1f159f5 écarté : pas de GB/GBC, fichier BIOS exigé, états mGBA non relus, 239 à 323 i/s contre 755 à 1 893. Ses 5 jeux FR fonctionnent. Ses ROMs de test ne sont pas concluantes (écran resté vide).

Bancs : `_3dstest/rust_proto/publics.py`, `mgba_ref.py`, `rejeu.py` (`--sauver`, et `--curseur` pour Saphir et Vert Feuille), `rba.py`, `porte2.py` puis `rejeu.py --hasard`, `relecture.py`.

NON testé pour GB/GBA : cause exacte du décalage de Rubis et Saphir au-delà d'une image, son comparé à mGBA, vitesse de mGBA sur le même banc.

### Essai DS (24/12/2026), pressenti : `dust`
Rapporté par le sous-agent ; vitesses de SoulSilver et Noire 2 et équipe de Diamant recontrôlées par l'orchestrateur. Porte de validation NON terminée.

| i/s en jeu, 3D affichée (60 = pleine vitesse) | Diamant | Platine | SoulSilver | Blanche | Noire 2 |
|---|---|---|---|---|---|
| `dust` x1 | 239-241 | 253-254 | 241-248 (contrôle 221-230) | 234-236 | 197-198 (contrôle 185-192) |
| `dust` x4, par instance | 193-212 | 197-209 | 189-213 (contrôle 177-192) | 174-189 | 155-169 (contrôle 143-155) |
| `pipit` corrigé x1 | 90-91 | écran noir | écran noir | 95 | 98-99 |

- `dust` : cinq jeux FR, sauvegarde chargée, équipe lue identique, son produit, horloge relue, états rejoués à l'identique, sauvegarde en jeu relue par l'éditeur Python et acceptée par DeSmuME. Aucun BIOS ni micrologiciel Nintendo nécessaire.
- `pipit` écarté : Platine et SoulSilver bloqués, image fausse, deux fois plus lent.
- Licence réglée : `emu-utils` et `arm-decoder` (sans licence) remplacées par des caisses écrites pour PKLab (GPL-3.0-only), sans ouvrir le code d'origine. Contrôle de l'orchestrateur : 0 écart sur les cinq jeux (45 121 671 octets chacun).
- `dust` adapté à Rust stable 1.100.1 : plus besoin de nightly.
- Réglages Wi-Fi à ajouter au micrologiciel généré, sinon « Erreur de communication » en 4G.
- Windows bride les processus sans fenêtre (240 contre 83 à 100 i/s) : désactiver avec `SetProcessInformation`.
- `dp.sav` : le jeu annonce un bloc corrompu que `save_editor.py` ne signale pas. À étudier.
- Banc : `_3dstest/rust_proto/ds` (`lance.py`, `lit_ram.py`, `vitesse.py`).

#### Porte de validation DS (24/12/2026) : passée avec réserves
Rapporté par le sous-agent, NON rejoué par l'orchestrateur. Référence : melonDS 068ef39 sans fenêtre, et vrai `melonDS.exe` 1.1 pour les sauvegardes.

| | Diamant | Platine | SoulSilver | Blanche | Noire 2 |
|---|---|---|---|---|---|
| Sauvegardes alternées `dust`/melonDS | 8/8 | 8/8 | 8/8 | 8/8 | 8/8 |
| ROM randomisée et ROM Hardcore + niveau max (marche, combat sauvage, sauvegarde) | OK | OK | OK | OK | OK |
| `dust` x1 / x4 (i/s) | 168-189 / 150-154 | 235-241 / 179-194 | 204-228 / 163-179 | 182-188 / 148-152 | 155-164 / 127-131 |
| melonDS interprète x1 / x4 | 189-190 / 156-169 | 182-186 / 152-174 | 159-173 / 112-124 | 140-142 / 123-125 | 113-123 / 104-110 |
| melonDS JIT x1 / x4 | 297-305 / 218-237 | 308-335 / 239-259 | 242-274 / 195-217 | 181-203 / 149-154 | 182-186 / 152-156 |

- Équipe, adversaire et position comparés à graine forcée : identiques, ou décalés d'une image ou d'une case. Sans forcer la graine, les deux émulateurs divergent dès le démarrage.
- Son : aucun trou sur 10 minutes de tampon simulé, 5 jeux ; NON écouté. rockwrestler 23/23 ; armwrestler : pages ALU, LOAD et LDM.
- Correctifs de `dust` : longueur de `CpuSet`/`CpuFastSet` (ARM9), division `0x80000000 / -1` (plantage), décompressions du BIOS ajoutées.
- NON testé : combat de dresseur Hardcore, effet du niveau maximum, partie longue, sans-fil, Linux, fonctions BIOS 12, 13 et 15 (non écrites, jamais appelées par les cinq jeux).
- `dp.sav` : la copie de secours (0x40000) est abîmée, la copie active est saine. `save_editor.py:316` ne le signale pas ; `save_repair.py:838` le donne en simple information.

### Essai 3DS (24/12/2026), pressenti : `zakuro` + exécution par lots + JIT à écrire
Rapporté par le sous-agent, sauf la ligne « Contrôle ». Porte de validation NON terminée.

| Mesure (i/s, 60 = pleine vitesse) | Y | RO | S | US |
|---|---|---|---|---|
| Interpréteur d'origine, x1 / x4 | 68-84 / 62-66 | 69-76 / 58-66 | 44-56 / 42-49 | 53-62 / 47-54 |
| Avec exécution par lots, x1 / x4 | 125 / 92-97 (combat) | 98-99 / 85-99 | 65 / 54-71 | 78 / 72-81 |
| Contrôle de l'orchestrateur, S x1 en marche | | | 48,4 puis 72,4 avec les lots | |
| Recompilé, x1 / x4 | 494-575 / 480-515 | NON testé | NON testé | NON testé |

- Quatre jeux lancés, vraie sauvegarde chargée, équipe lue aux adresses d'`azahar_reader`. Combat vu sur Y et US.
- Le processeur ARM11 prend 92 à 96 % du temps. Les lots donnent les mêmes registres et la même mémoire que l'original après 400 images.
- Recompilation écartée pour les joueurs : 22 min pour Y sur 12 fils, 1,1 Go temporaire, DLL de 242 Mo dérivée du jeu donc non distribuable. Une ROM Hardcore garde 551-573 i/s avec la DLL d'origine.
- Sauvegarde : copier `00000001.metadata` en `savedata/<ID>.format`, sinon le jeu annonce des données corrompues.
- `recomp-abi` remplaçable par une caisse maison (essai `sansabi`).
- Repli : Azahar libretro (C++, NON Rust), équipe retrouvée malgré azahar#2667 ; vitesse et image non validées.
- Banc : `python _3dstest/rust_proto/ctr/scripts/multi.py S LOT=1`.

#### Porte de validation 3DS (24/12/2026) : passée avec réserves, JIT adopté
Rapporté par le sous-agent, sauf la ligne « Contrôle ».

| i/s | Y | RO | S | US |
|---|---|---|---|---|
| x1, lots puis JIT | 104 puis 265 | 102 puis 263 | 76 puis 253 | 80 puis 248 |
| x4 (la plus lente), lots puis JIT | 95 puis 196 | 88 puis 194 | 69 puis 179 | 52 puis 158 |
| Contrôle de l'orchestrateur, PC chargé, x1 en marche | | | 73 puis 162 | |
| Écarts JIT / interpréteur | 0 sur 20,6 M | 0 sur 15,4 M | 0 sur 20,2 M | 0 sur 33,1 M |
| Sauvegarde vers Azahar et retour | oui | oui | oui | oui |

- Sauvegardes par journal (`host_archive.rs`, relu par l'orchestrateur) : ancienne sauvegarde intacte 8 coupures sur 8, reprise 12 sur 12. Avant ce correctif, une coupure abîmait 4 à 14 blocs.
- Fermé : `format` et `delete` gardent une copie (`savedata-secours`, console 1 seulement, sans limite : elle peut être la seule trace d'une sauvegarde). Reste : sans `.format` marqué `duplicate_data`, l'écriture est directe ; `Cargo.lock` cite encore `3dsrecomp`.
- Cœurs économes de Windows : RO tombe à 43 i/s avec JIT. PKLab devra choisir les cœurs rapides.
- Dix minutes de touches au hasard par jeu, état final identique avec JIT et avec lots.
- Lot 2 (25/12/2026), détails dans `_3dstest/rust_ctr4/RESULTAT_2.md` : sauvegarde en jeu et reprise sur RO ; six triches identiques à Python sur RO et US, Multi Exp vérifiée en combat (code modifié sous JIT, dans les deux sens) ; 36 coupures avec JIT, fichier du joueur toujours valide ; argent, équipe, sac et position égaux à Azahar (Y : position non comparée) ; combats égaux à Python sur RO, US, Y et sur RO et S randomisés.
- `extdata` : reprise d'Azahar au lancement sans rien remplacer, conservée dans la console 1, y compris après une chasse ; ne revient pas vers Azahar.
- Sauvegarde 3DS écrite chez le joueur en moins de 0,5 s (1,3 s avant).
- NON testé : son écouté, combat de dresseur Hardcore 7G, longue partie, coupure de courant, Saphir Alpha, X, Lune, Ultra-Lune.
- Licences : zakuro MIT, cranelift 0.135 Apache-2.0 avec exception LLVM.

## Étape 0 : fenêtre
Décision : `wry` 0.58 + `tao` 0.38 + `axum` 0.8. Option écartée : Tauri 2.

| Mesure (24/12/2026, `pklab.html` réelle, fenêtre cachée) | wry + axum | Tauri 2 + axum |
|---|---|---|
| Exe | 1,7 Mo | 6,6 Mo |
| Mémoire privée, WebView2 compris | 502 à 531 Mo | 492 à 527 Mo |
| Page prête, 5 essais alternés après un premier | 7,9 à 20,0 s, médiane 8,7 | 6,0 à 14,7 s, médiane 11,6 |

- Critère : mémoire équivalente, temps non départageables ; la page n'utilise que HTTP, donc le pont et le paquet Tauri ne servent à rien ici, et l'exe est plus petit.
- Temps NON représentatifs : quatre portages compilaient en même temps. Le relevé wry compte en plus 300 ms d'attente ajoutés par l'essai. À remesurer au calme contre la version Python.
- Piège : avec GCC, `WebView2Loader.dll` doit être à côté de l'exe (sinon code 3221225781). Tauri la copie, pas wry : à fournir à la livraison.
- Bancs : `_3dstest/rust_proto/fenetre/essai.py` (compilation), `mesure.py` (mesure).
- NON testé : fenêtre visible, boîtes de dialogue de fichiers, agrandissement, icône, fermeture, Linux (WebKitGTK), appels `/api` réels (réponses vides dans l'essai).

## Briques Rust
| Brique | État | Preuve | NON testé |
|---|---|---|---|
| `pklab-data::pyrand` (hasard de Python) | vérifié | 16 graines x 400 opérations identiques à Python 3.11.9 (`tests/python_oracle.rs`) | graine entière au-delà de 64 bits ou négative (non utilisée) |
| `pklab-data::pyjson` (`json.dumps`) | vérifié | plus de 5 000 décimaux et 4 documents identiques | texte `-0` ou entier de plus de 64 bits lu depuis un JSON |
| `pklab-emu` (interface commune, cœurs GB et GBA) | porté | 11 tests : Flash, horloge des `.sav`, états, tailles fausses, son | voir la porte de validation |
| `pklab-emu` (cœur DS, écriture du `.sav`) | porté | 32 tests dans la caisse ; rapporté par le sous-agent : image et sauvegarde identiques au banc sur 5 jeux, 30 allers-retours melonDS sur 30, 60 arrêts brutaux sans perte, 188 à 250 i/s x1 et 131 à 165 x4 | son écouté, micro, longue partie, réveil par touche ou alarme dans un vrai jeu, conflit de `.sav` en vraie partie. Veille faite (`set_lid_closed`, `is_sleeping`) ; `.sav` modifié ailleurs copié en `.secours-DATE.sav` avant remplacement ; `.dsv` : l'application passe par `convert::check_file` puis `convert_file` ; états DS d'avant cette tranche refusés ; fichiers `.pklab-*` abandonnés supprimés à l'ouverture |
| `pklab-save` (lecture, édition, réparation, conversion, copies, états melonDS) | porté | 77 tests ; 9 851 éditions et 1 634 réparations ou conversions de vraies sauvegardes identiques à Python | jeu réel ; pannes simulées (`fsync`, copie de secours) ; routes de `app.py` |
| `pklab-rom` (randomizers 2G à 7G, Hardcore, plafonds, natures, chance de shiny, recherche de ROMs) | porté | 59 tests ; rapporté par le sous-agent : 2 023 cas sur 17 ROMs, 620 cas d'outils et 8 copies 3DS entières identiques à Python | ROMs 6G/7G créées par Rust : voir la 3DS ; dresseurs 4G/5G lancés par script, plafond essayé à 0 badge seulement. 10 ROMs 4G/5G créées par Rust jouées (combat de dresseur fini, plafond exact) ; Linux non compilé ; disque réellement plein. 16 ROMs 2G/3G créées par Rust jouées dans `pklab-emu` (démarrage, marche, combat, sauvegarde, redémarrage). Soleil Hardcore : 7,6 s contre 10,2 s en Python |
| `pklab-live` (lecture en direct 2G/3G, écritures, journal, cartes) | porté en 2G/3G | 36 tests ; rapporté par le sous-agent : vrai mGBA sur 24 passages, 41 398 sorties des ponts et 78 795 sorties d'interface sans écart à mémoire égale | application, vraie partie, téléchargement des cartes, ROMs non françaises ; rejeu de Rubis et Saphir en combat décalé de quelques images |
| `pklab-relay` (serveur relais) | porté | 41 tests ; rejoué par l'orchestrateur : 6 x 3000 requêtes, 1 009 étapes WebSocket, bases échangées dans les deux sens et 40 tests Python, 0 écart (binaire d'essai `horloge-essai`) | Linux, Python 3.10 du service réel, HTTPS ou proxy réel, vrai client, charge prolongée |
| `pklab-live` (lecture en direct 4G/5G, écritures, journal, cartes) | porté en 4G/5G | 55 tests dans la caisse ; rapporté par le sous-agent : 96 978 lectures, 5 885 écritures, 4 559 zones de cartes sans écart | application, vraie partie ; dresseurs, doubles, triples et statuts seulement sur RAM fabriquée ; Multi Exp modifie du code : à vérifier avec le cœur DS ; `tests/nds_maps.rs` ne compare rien sans les ROMs locales |

Vérifications : `python C:\pkmn\rust\cargo.py check` (fmt, clippy, tests). Références régénérées par `rust/oracle/`.

## Bugs Python trouvés pendant le portage (reproduits, NON corrigés)
- 3G : une espèce inconnue avec une somme de contrôle juste fait planter `check_mon` (TypeError) et bloque le chargement.
- 4G/5G : un numéro de boîte hors limites écrit dans une autre zone ou allonge le fichier. 2G : équipe 7 et boîte 14 écrivent hors zone.
- 6G/7G : une liste d'EV qui n'a pas 6 valeurs décale les données.
- Taux de capture : une ROM remplacée au même chemin garde les taux de l'ancienne ; aucun taux sur une ROM 3G « tous réglages » (`species_table` : table stats introuvable).
- Éditeur : `write_mon` (`save_editor.py:643`) ne vérifie pas le numéro de boîte ; une boîte inexistante abîme une sauvegarde 4G/5G. Jamais envoyé par la page. `pklab-save` refuse tout emplacement hors limites (écart voulu).
- `app.py:826` : `created_roms_dirs.json` écrit sans fichier temporaire.
- Échanges coop 3G avec deux emplacements de sauvegarde valides : le Pokémon ne part pas, l'autre joueur le reçoit, l'échange reste en attente. Reproduit en simulation avec le code Python ; vrai jeu en cours (`_3dstest/rust_proto/coop/banc/preuve3g`).
- Réseau : réponse HTTP mal formée non interceptée (`social_client.py:110`) ; fichier temporaire laissé (`:90`) ; paquet absent ou invalide = erreur (`coop_direct.py:393`) ; mandataire SOCKS = flux arrêté (`coop_stream.py:243`) ; état mal formé = vue spectateur arrêtée sans message (`coop_battle_stream.py:185`) ; journal non préparé laissé après annulation, sans danger (`app.py:5128`).
- Mise à jour (`updater.py`) : plus de `PKLab.exe` si l'arrêt tombe entre les deux renommages (risque conservé au passage vers Rust) ; `_light_version` efface des fichiers avant `recover()`, version mélangée à 6 coupures sur 40 ; ancien exe jamais remis si le nouveau a disparu ; archive invalide non interceptée ; noms réservés acceptés ; pas de verrou sur la mise à jour de l'exe (lu, pas reproduit).
- Coop 4G de nuit : la mesure de teinte (`coop_ds_walk.Tint`) est rejetée sur Platine (61,7) et SoulSilver (55,9, limite 40) ; le partenaire garde ses couleurs de jour. Même résultat en Python et en Rust sur la même image, conservé.
- 6G : des coordonnées NaN ou infinies font échouer `round` (`azahar_reader.py:463`) et la carte n'est pas mise à jour.
- 7G : le nom de sortie par défaut d'une ROM créée n'est pas numéroté et peut écraser une copie existante.
- 2G/3G : sur une ROM « tous réglages », la lecture des évolutions par échange (et de la table des espèces en 3G) échoue ; `app.py` se rabat sur les données d'origine.
- 2G : `starterText` sur une ROM non française échouerait (lu dans le code, NON essayé).
- 4G : sans `map_cache/pokeplatinum/charmap.txt`, les boss ne sont pas reconnus.
- Images 3DS : une `bflim` pivotée non carrée sort décalée.
- 4G/5G, `nds_reader.py:932` : `KeyError` sur `nickname` si l'adversaire a une somme de contrôle fausse mais le même PID ; toute la lecture échoue.
- `app.py`, `request_redetect` : ne remet pas à zéro `hist_trainer`, `tr5_try` ni `game_clock`.
- Relais, `coop_battle_stream.py:18` : `social_relay` importé deux fois ; une erreur sur l'auteur d'un message ferme le flux de combat sans acquittement.
- Relais, `social_relay.py:633` : JSON trop imbriqué ou nombre trop grand, connexion coupée sans réponse.
- Relais, `social_coop.py:171` : `kicked_links` non validé, erreur 503 ou coupure. `social_coop.py:351` : `TransportPackets.pairs` purgé trop tard.
- Relais, `social_relay.py:44` : code refusé si ses tirets dépassent 16 caractères.
- Coop Noire 2/Blanche 2, `coop_trade_files._live_words` : un don ou une vente de Pokémon d'équipe (sans Pokémon en retour) avec une équipe de 2 ou 3 réécrit toute la zone d'équipe (216 à 324 mots) et dépasse les 1 756 octets du crochet (« White 2 command is too large »). L'autre joueur est servi, l'écriture en jeu échoue à chaque reprise. Vu sur le banc Rust, taille mesurée avec le code Python ; à 6 Pokémon l'écriture tient.
- Coop Noire 2/Blanche 2 : un état rapide fait en coop puis repris seul garde le partenaire affiché, immobile (vu en Rust, Python pareil d'après le code). Après un arrêt brutal, le dossier `bw2-<hex>` (512 Mo) reste sur le disque.
- Chasse x4 Rubis Oméga : les adresses du hasard de `shiny4_azahar.py` sont fausses pour la ROM d'essai, les quatre parties Python y ont donc le même hasard (d'après le code). Écart voulu en Rust : adresses Python d'abord, puis `0x08C55E68`, `0x08C55E64`, `0x08C55E24`, écriture seulement après validation. Saphir Alpha : même table, NON testé.
- Page du spectateur, `data/social.js:479` : appelle `typeTagList`, retirée de `pklab.html` par 661ff66 (22/12). Dès que l'équipe du joueur arrive, l'affichage s'arrête sans message : ni équipe ni tchat. Touche la 1.0.7 Python et la version Rust (même page) ; la 1.0.6 contient encore la fonction. Corrigé côté Rust seulement (25/12, choix de l'utilisateur) : `window.js` ajoute la fonction à la page ; équipe et tchat vus en vraie fenêtre. Reste dans la 1.0.7 Python, NON rejoué dans le PKLab Python.
- Spectateur, `app.py:7940` : la disposition « spectating » n'est appliquée qu'aux jeux DS. En partie GB ou GBA, le jeu reste affiché par-dessus le direct. Corrigé côté Rust (25/12, accord de l'utilisateur) : tous les jeux sont masqués, 3DS comprise ; vu en vraie fenêtre sur Émeraude, NON vu en 3DS. Si le réseau coupe, le jeu revient quand le joueur quitte le direct, comme Python sur DS.
- `coop_spectator.py:253` : `notify_watched_player` n'est jamais appelé, un message privé de spectateur ne fait pas de bulle.
- Coop hors Noire 2/Blanche 2 : le clic sur une bulle de combat ouvre un dialogue aussitôt refermé (écart voulu en Rust : la réponse s'ouvre).
- `tracker.py`, `soul_status` : `starter` et `team: "auto"` dans la même demande lient deux fois le même Pokémon ; la page ne le fait pas.

## Objets du randomizer corrigés dans Python et dans Rust (25/12/2026)
Plainte : « Objet pas aléatoires parfois ». Même correction des deux côtés (`randomizer_items.py`, `pklab-rom/src/items.rs`), sans écart entre les deux ; 170 références (10 cas x 17 ROMs) refaites, 2 023 cas sur 2 023 identiques (`PKLAB_CORPUS=tout`).
- Sol, cachés, magasins : aucun objet modifiable ne garde sa place, en mélange comme en aléatoire (0 sur 17 ROMs ; avant, jusqu'à 13 par catégorie).
- 3G et 4G : objets rares et CS au sol ou cachés désormais gardés. Avant, l'aléatoire les supprimait (Clé Galaxie, Carte Magnétique, Clé Stockage).
- 6G : la table finit par 199 (Y) ou 166 (Rubis Oméga) lignes de remplissage « Potion », retirées du mélange.
- 2G : 8 (Or, Argent) ou 7 (Cristal) objets cachés manquaient (cartes hautes ou sans passage). 87 et 85, comme dans pokegold et pokecrystal.
- Dons des personnages, avec `fieldItems` : Or et Argent 38, Cristal 64, Rubis, Saphir et Émeraude 47, Rouge Feu et Vert Feuille 2, Diamant 35, Platine 41, SoulSilver 35. Gardés : Master Ball, Poké Ball, CT/CS, objets rares, objets demandés par un script, baies en 3G et 4G, Balls de Noigrumes en 2G, comptoirs de lots en 4G. 5G à 7G : non modifiés, dit dans le rapport.
- NON testé en jeu. Bancs : `_3dstest/objets` (`mesure.py`, `relit.py`).

## Défaut connu du cœur `rgba`, à corriger
- `rgba-gba/src/memory.rs` : `patch16` et `patch32` comparent l'adresse complète à la taille de la ROM et faussent `rom_size` ; `patch8` ignore la ROM. Ne touche que les codes de triche et le débogueur de `rgba`, que PKLab n'appelle pas.

## Comparaison finale (25/12/2026)

Livrable `_3dstest/rust_exe_110b/PKLab.exe`, sha256 `359BEC67…`, face à `_3dstest/exe_107ze/PKLab.exe`. Même PC, muet, bureau caché, 7 ouvertures alternées (`compare_fen.py`). Mémoire privée de tous les processus, WebView2 et émulateurs compris.

| | Python 1.0.7 | Rust 1.1.0 |
|---|---|---|
| Taille de l'exe | 93,0 Mo | 49,3 Mo |
| Page chargée, médiane (min à max) | 4,54 s (4,50 à 4,60) | 0,63 s (0,62 à 0,73) |
| Première ouverture après la copie | 5,58 s | 3,62 s |
| Mémoire, bibliothèque | 578 Mo | 502 Mo |
| Mémoire, Émeraude / Or / Platine | 640 / 513 / 854 Mo | 466 / 329 / 550 Mo |
| Vitesse normale | 60 i/s | 60 i/s |
| Vitesse maximale, Émeraude / Or / Platine | 1 100 / 2 183 / 392 i/s | 695 / 2 923 / 270 i/s |

Rust est plus lent en accéléré sur GBA et DS. Vitesse maximale 3DS NON comparée ici.

### Composants non Rust du livrable
- `aws-lc` (C et assembleur) : chiffrement des connexions.
- SQLite (C), par `libsqlite3-sys`.
- `WebView2Loader.dll` (Microsoft), embarquée, et le moteur WebView2 de Windows ; WebKitGTK et GTK sous Linux.
- `pklab.html` et ses scripts (JavaScript), gardés tels quels.
- Cinq générateurs de données restent en Python, jamais livrés au joueur.

### Contrôles du livrable
- Lancement isolé (`propre_fen.py`) : PATH réduit à Windows, aucun dossier d'émulateur ; Émeraude, Or, Platine et Y à 60 i/s, seuls processus `PKLab.exe` et WebView2, aucune bibliothèque hors Windows. Sur ce PC : NON essayé sur une machine vierge.
- Page : 55 tests Playwright sur 55, 734 fichiers servis identiques au disque.
- Migration Python, Rust, Python sur une copie : aucun fichier disparu, équipes identiques sous Rust, réglages et profil gardés. Les états rapides DS ne passent pas d'une version à l'autre, dans les deux sens.

### Dernier livrable : `_3dstest/rust_exe_110e/PKLab.exe` (25/12/2026)
- 49 356 692 octets, sha256 `253D03EC…`, code 98e157f. Remplace 110b, 110c et 110d. Les mesures du tableau ci-dessus restent celles de 110b.
- Écart voulu avec Python, détection instantanée (34b9a23) : `detect-status` répond dès que la ROM est reconnue, l'équipe vient du `.sav` jusqu'à la vraie lecture. En vraie fenêtre (110c, `instant_fen.py`), équipe affichée en 1,0 s (Or), 0,5 s (Émeraude), 0,6 s (Platine), 1,0 s (Y), même équipe ensuite en jeu.
- « À propos », « Mises à jour » et « Paramètres » en grande page (`pklab.html`, partagée avec Python). « À propos » décrit la version Rust (rgba, dust, zakuro) : faux pour un nouvel exe Python.
- Page : 57 tests sur 57 sur cet exe, 734 fichiers identiques au disque. Defender : rien trouvé. Migration et lancement isolé NON rejoués sur 110e.
- NON testé : nouvelle partie sur vraie ROM et coop avec l'aperçu.
- À écrire avant publication : nouveautés de la 1.1.0 (la page s'arrête à la 1.0.2).

## Modules Python
Répartition provisoire, à ajuster pendant le portage. 113 modules.

| Module | Lignes | Destination | État | Preuve ou raison |
|---|---|---|---|---|
| `app.py` | 8317 | pklab-app | en partie | fenêtre, API locale, bibliothèque, éditeur, outils ROM ; 10 jeux GB/GBA/DS lancés, joués et sauvegardés dans la fenêtre (muet, bureau caché) ; 13 jeux depuis ; vitesse, états rapides, triches, touches, manettes et écrans DS branchés (vraie manette NON testée) ; cartes, chances de capture, chasse x4, 3DS, réseau, coop (Noire 2/Blanche 2, dialogues et spectateur compris) et mise à jour branchés ; livrable ouvert 7 fois : 3,6 s juste après la copie, puis 0,6 à 0,7 s ; les 9 s d'avant ne sont pas revenues, cause non prouvée |
| `azahar_moves.py` | 17 | pklab-live | porté | attaques, PP, statuts, stades ; 0 écart rapporté |
| `azahar_reader.py` | 709 | pklab-live | porté | 25 430 lectures et 4 840 actes comparés, 0 écart rapporté ; branché au cœur 3DS intégré ; pilotage d'Azahar externe sans objet |
| `azahar_screens.py` | 142 | pklab-live | sans objet | retrouve l'image dans la fenêtre d'Azahar ; le cœur 3DS est intégré et place lui-même ses écrans |
| `azahar_setup.py` | 99 | pklab-live | sans objet | télécharge Azahar ; le cœur 3DS est intégré |
| `build_fiche_data.py` | 239 | pklab-data | non porté | générateur de données lancé à la main, jamais chez le joueur : reste en Python |
| `build_gen6_data.py` | 68 | pklab-data | non porté | générateur de données lancé à la main, jamais chez le joueur : reste en Python |
| `build_gen7_data.py` | 64 | pklab-data | non porté | générateur de données lancé à la main, jamais chez le joueur : reste en Python |
| `build_i18n.py` | 184 | pklab-data | non porté | générateur de données lancé à la main, jamais chez le joueur : reste en Python |
| `build_strat_sets.py` | 225 | pklab-rom | non porté | générateur de données lancé à la main, jamais chez le joueur : reste en Python |
| `bw2_coop_actor.py` | 438 | pklab-coop | porté | branché (`crew/white2.rs`) ; vu en vraie fenêtre Noire 2 et Blanche 2, autre joueur simulé ; plus de deux joueurs NON testés |
| `bw2_coop_live.py` | 226 | pklab-coop | porté | branché (`crew/white2.rs`) ; vu en vraie fenêtre Noire 2 et Blanche 2, autre joueur simulé ; échanges complets vus sans fenêtre, dont objets et argent |
| `bw2_coop_nameplate.py` | 785 | pklab-coop | porté | comparé à Python (230 490 actions) ; branché (`crew/white2.rs`) ; vu en vraie fenêtre Noire 2 et Blanche 2, autre joueur simulé ; écarts voulus : aucun envoi depuis un dialogue fermé, petite police |
| `bw2_coop_party.py` | 280 | pklab-coop | porté | branché (`crew/white2.rs`) ; vu en vraie fenêtre Noire 2 et Blanche 2, autre joueur simulé ; plus de deux joueurs NON testés |
| `bw2_coop_patch.py` | 195 | pklab-rom | porté | 107 cas et 11 ROMs identiques, rapporté ; copie préparée lancée puis effacée en vraie fenêtre Noire 2 et Blanche 2 |
| `bw2_coop_rom.py` | 242 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `bw2_coop_story.py` | 117 | pklab-coop | porté | branché ; victoires partagées désactivées comme dans PKLab |
| `capture.py` | 556 | pklab-app | porté | `pklab-rom/src/capture` ; 1 500 situations et 47 ROMs, pourcentages identiques, rapporté |
| `check_release.py` | 162 | pklab-update | testé | remplacé par `pklab-livraison verifier` ; la version Python ne lit pas un exe Rust |
| `coop_any.py` | 145 | pklab-coop | porté | position, liaisons et dialogues branchés (`crew.rs`), vus en vraie fenêtre ; 3DS en pause comme Python |
| `coop_battle_stream.py` | 567 | pklab-relay | porté | serveur (`pklab-relay`) et client (`pklab-net`) portés ; NON déployé |
| `coop_collision.py` | 135 | pklab-coop | porté | `ds/touch.rs` ; branché dans l'application ; marche à deux en vraie fenêtre OK |
| `coop_ctr_walk.py` | 240 | pklab-net | écarté | coop 3DS en pause dans Python (`coop_3ds_paused`), même refus en Rust ; code non atteignable par un joueur, donc NON porté |
| `coop_dialogue_any.py` | 84 | pklab-coop | porté | comparé à Python par le sous-agent (230 490 actions), écart voulu : aucun envoi depuis un dialogue fermé ; branché dans l'application ; ouvert en vraie fenêtre sur Émeraude et Platine (parler, message envoyé et reçu, échange ouvert, offre) ; manette, souris et textes longs NON testés |
| `coop_dialogue_ds.py` | 222 | pklab-coop | porté | comparé à Python par le sous-agent (230 490 actions), écart voulu : aucun envoi depuis un dialogue fermé ; branché dans l'application ; ouvert en vraie fenêtre sur Émeraude et Platine (parler, message envoyé et reçu, échange ouvert, offre) ; manette, souris et textes longs NON testés |
| `coop_direct.py` | 447 | pklab-net | porté | `pklab-net` ; comparé à Python par le sous-agent, 0 écart ; branché dans l'application |
| `coop_ds_walk.py` | 760 | pklab-coop | porté | `ds/` (déplacement, caméra, teinte, profondeur) ; branché dans l'application ; marche à deux en vraie fenêtre OK sur Platine, SoulSilver, Blanche ; Noire 2/Blanche 2 : voir `bw2_coop_actor.py` |
| `coop_maps.py` | 232 | pklab-coop | porté | `ds/frame.rs`, `links.rs` ; branché dans l'application |
| `coop_mgba.py` | 171 | pklab-coop | sans objet | pilotage de mGBA externe inutile, émulateur intégré ; le rendu des noms est dans `plate.rs` |
| `coop_overlay_any.py` | 264 | pklab-net | porté | plaques, bulles, zones et personnages dans `pklab-coop` (`plate`, `toast`, `gb`, `ds`) et `crew.rs` ; vu en vraie fenêtre ; réglages mGBA et cadrage melonDS sans objet ; 3DS en pause comme Python |
| `coop_soul_link.py` | 223 | pklab-relay | porté | serveur (`pklab-relay`) et client (`pklab-net`) portés ; NON déployé |
| `coop_spectate_store.py` | 97 | pklab-relay | porté | réponses et base identiques à Python (rejoué par l'orchestrateur) ; NON déployé |
| `coop_spectator.py` | 391 | pklab-net | porté | `pklab-net` ; comparé à Python par le sous-agent, 0 écart ; branché (`spectate.rs`, `lens.rs`) ; image vue dans les deux sens en vraie fenêtre sur Émeraude et Platine, relais local |
| `coop_sprites.py` | 207 | pklab-coop | porté | `gb/` ; branché dans l'application ; marche à deux en vraie fenêtre OK sur Émeraude, Rouge Feu, Cristal |
| `coop_stream.py` | 262 | pklab-relay | porté | serveur (`pklab-relay`) et client (`pklab-net`) portés ; NON déployé |
| `coop_talk.py` | 89 | pklab-coop | porté | comparé à Python par le sous-agent (230 490 actions), écart voulu : aucun envoi depuis un dialogue fermé ; branché dans l'application ; ouvert en vraie fenêtre sur Émeraude et Platine (parler, message envoyé et reçu, échange ouvert, offre) ; manette, souris et textes longs NON testés |
| `coop_trade_any.py` | 566 | pklab-net | porté | `pklab-net` ; comparé à Python par le sous-agent, 0 écart ; branché dans l'application ; 2 139 échanges coupés sans perte ni doublon sur mémoire simulée ; en vrai jeu, voir coop_trade_live.py |
| `coop_trade_dialogue.py` | 963 | pklab-coop | porté | comparé à Python par le sous-agent (230 490 actions), écart voulu : aucun envoi depuis un dialogue fermé ; branché dans l'application ; ouvert en vraie fenêtre sur Émeraude et Platine (parler, message envoyé et reçu, échange ouvert, offre) ; manette, souris et textes longs NON testés |
| `coop_trade_files.py` | 485 | pklab-net | porté | `pklab-net` ; comparé à Python par le sous-agent, 0 écart ; branché dans l'application ; 2 139 échanges coupés sans perte ni doublon sur mémoire simulée ; en vrai jeu, voir coop_trade_live.py |
| `coop_trade_live.py` | 277 | pklab-coop | porté | échanges en vraie fenêtre, avec et sans coupure, OK sur Émeraude, Rouge Feu, Cristal, Platine, SoulSilver, Blanche (autre joueur simulé) ; reprise après coupure corrigée (6297c73) |
| `coop_trade_store.py` | 124 | pklab-relay | porté | réponses et base identiques à Python (rejoué par l'orchestrateur) ; NON déployé |
| `crash_report.py` | 106 | pklab-app | porté | `pklab-net` ; comparé à Python par le sous-agent, 0 écart ; branché dans l'application |
| `ctr_avatar.py` | 290 | pklab-live | écarté | coop 3DS en pause dans Python (`coop_3ds_paused`), même refus en Rust ; code non atteignable par un joueur, donc NON porté |
| `ctr_field.py` | 363 | pklab-live | écarté | coop 3DS en pause dans Python (`coop_3ds_paused`), même refus en Rust ; code non atteignable par un joueur, donc NON porté |
| `ctr_hero.py` | 992 | pklab-live | écarté | coop 3DS en pause dans Python (`coop_3ds_paused`), même refus en Rust ; code non atteignable par un joueur, donc NON porté |
| `ctr_maps.py` | 358 | pklab-live | porté | cartes de 8 ROMs, 0 écart rapporté ; `world_of` reste à porter pour la coop |
| `ctr_rom.py` | 610 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `discord_presence.py` | 161 | pklab-app | porté | `discord.rs` ; relu face à Python, affichage dans un vrai Discord NON vu |
| `ds_water.py` | 125 | pklab-live | porté | 4G/5G identique à Python sur images de RAM et ROMs FR ; branché dans l'application |
| `engine.py` | 237 | pklab-data | porté | 2G à 7G dans `pklab-live` ; identique à Python et aux ponts Lua à mémoire égale (2G/3G) ; branché dans l'application |
| `games.py` | 72 | pklab-data | porté | 4G/5G identique à Python sur images de RAM et ROMs FR ; branché dans l'application |
| `games_gen3.py` | 34 | pklab-live, pklab-save | porté | `gen3/party.rs`, `tables.rs`, `data.rs` ; branché par `pklab-play` et l'éditeur |
| `gen2_maps.py` | 185 | pklab-live | porté | identique à Python et aux ponts Lua à mémoire égale (2G/3G) ; NON branché à l'application |
| `gen3_engine.py` | 25 | pklab-live | porté | `engine.rs`, `gen3/decode.rs` ; branché par `pklab-play` |
| `gen3_maps.py` | 586 | pklab-live | porté | identique à Python et aux ponts Lua à mémoire égale (2G/3G) ; NON branché à l'application |
| `gen4_maps.py` | 922 | pklab-live | porté | 4G/5G identique à Python sur images de RAM et ROMs FR ; NON branché à l'application |
| `gen5_maps.py` | 536 | pklab-live | porté | 4G/5G identique à Python sur images de RAM et ROMs FR ; NON branché à l'application |
| `hardcore.py` | 482 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `i18n.py` | 71 | pklab-rom, pklab-app | porté | `pklab-rom/src/i18n.rs`, `pklab-app/src/lang.rs` ; branché |
| `level_cap_ctr.py` | 296 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `level_cap_ds.py` | 418 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `level_cap_gb.py` | 293 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `make_update.py` | 57 | pklab-update | testé | remplacé par `pklab-livraison maj` |
| `map_worker.py` | 47 | pklab-live | porté | identique à Python et aux ponts Lua à mémoire égale (2G/3G) ; branché dans l'application |
| `melon_depth.py` | 490 | pklab-live | porté | `pklab-coop/src/ds/depth.rs`, branché (`crew.rs`, `with_depth`) ; lecture dans le processus melonDS sans objet |
| `melon_layout.py` | 91 | pklab-live | sans objet | clique dans les menus de melonDS ; disposition gérée par `pklab-app/src/dual.rs` |
| `melon_screens.py` | 156 | pklab-live | porté | `pklab-app/src/dual.rs` ; branché, testé contre la version Python |
| `melonds_runtime.py` | 82 | pklab-app | sans objet | installe melonDS ; le cœur DS est intégré |
| `melonds_states.py` | 235 | pklab-save | vérifié | 22 reconnaissances et 66 migrations identiques ; numéro interne du fichier absent sous Windows ; NON testé en jeu |
| `memecrypto.py` | 191 | pklab-save | vérifié | identique à Python sur sauvegardes synthétiques et réelles ; NON testé en jeu |
| `mon_stats.py` | 37 | pklab-live | porté | `engine.rs` ; `clean_evs` remplacé par le type des EV ; branché par `serialize_mon` |
| `mon_weights.py` | 54 | pklab-data | porté | `pklab-rom/src/capture` |
| `nature_ctr.py` | 110 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `nature_ds.py` | 176 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `nature_gb.py` | 79 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `nds_gfx.py` | 92 | pklab-rom | porté | `nds/gfx.rs` ; seule la première cellule est lue, comme `randomizer.py` ; branché par le randomizer 5G |
| `nds_mem.py` | 102 | pklab-live | supprimé | le cœur DS intégré fournit directement sa RAM ; plus de recherche dans un processus melonDS |
| `nds_reader.py` | 977 | pklab-live | porté | 4G/5G identique à Python sur images de RAM et ROMs FR ; NON branché à l'application |
| `nds_rebuild.py` | 476 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `nitro3d.py` | 313 | pklab-data | porté | 4G/5G identique à Python sur images de RAM et ROMs FR ; NON branché à l'application |
| `osdep.py` | 642 | pklab-app | porté | `desktop.rs`, `win.rs`, `bin.rs` (corbeille Linux sans `gio`), `pklab-update/guard.rs` ; pilotage d'émulateurs externes sans objet ; partie Linux NON compilée ni testée |
| `paths.py` | 91 | pklab-app (`paths.rs`), pklab-update | porté | dossiers, ports d'essai, ressources ; restes de mise à jour légère effacés (`update_passage.py`), installation Python 1.0.7 reprise (`migration_fen.py`) |
| `pokedata.py` | 1829 | pklab-data | porté | tables de `pklab-live/src/tables.rs`, régénérées par `rust/oracle/live_tables.py` le 25/12 : identiques à l'octet |
| `randomizer.py` | 2026 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `randomizer_ctr.py` | 815 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `randomizer_gen2.py` | 1456 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `randomizer_gen3.py` | 1267 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `randomizer_gen4.py` | 1197 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `randomizer_gen6.py` | 1039 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `randomizer_gen7.py` | 838 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `randomizer_output.py` | 11 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `rom_finder.py` | 254 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu ; liste des lecteurs Windows à fournir |
| `save_convert.py` | 306 | pklab-save | vérifié | identique à Python sur sauvegardes synthétiques et réelles ; NON testé en jeu |
| `save_copies.py` | 250 | pklab-save | vérifié | identique à Python sur sauvegardes synthétiques et réelles ; NON testé en jeu |
| `save_editor.py` | 1764 | pklab-save | porté | identique à Python sur sauvegardes synthétiques et réelles ; NON testé en jeu ; lectures de ROM branchées, 18 508 opérations identiques sur 47 ROMs |
| `save_gen2.py` | 622 | pklab-save | porté | identique à Python sur sauvegardes synthétiques et réelles ; NON testé en jeu ; lectures de ROM branchées |
| `save_gen6.py` | 524 | pklab-save | vérifié | identique à Python sur sauvegardes synthétiques et réelles ; NON testé en jeu |
| `save_gen7.py` | 228 | pklab-save | vérifié | identique à Python sur sauvegardes synthétiques et réelles ; NON testé en jeu |
| `save_repair.py` | 924 | pklab-save | vérifié | identique à Python sur sauvegardes synthétiques et réelles ; NON testé en jeu |
| `shiny4.py` | 801 | pklab-live | porté | `pklab-play` ; prouvé sur Émeraude et SoulSilver, seuil shiny forcé ; copie `.avant_shiny4_garde` dans tous les jeux ; 3DS : ligne suivante ; Soul Link sur quatre parties : test `faint` sur les parties hors combat (3 K.O., combat épargné), NON vu en vraie partie |
| `shiny4_azahar.py` | 470 | pklab-play (`hunt/ctr.rs`) | porté | quatre consoles intégrées au lieu de copies d'Azahar ; sans fenêtre sur US, S, Y et Rubis Oméga : hasards différents, 60 i/s, arrêt sur un adversaire shiny écrit en mémoire (RO, Y, US), sauvegarde intacte même processus tué ; vraie fenêtre sur Soleil (`ctr_chasse_fen.py`) : grille, tactile par case, reset, quitter, garder, sauvegarde en jeu, copie de secours exacte, relance. NON testé : X, Saphir Alpha, Lune, Ultra-Lune, son, shiny naturel, longue chasse. Plus aucune copie laissée par les consoles 2 à 5 (25/12) |
| `shiny_patch.py` | 385 | pklab-rom | porté | sorties identiques à Python sur vraies ROMs FR ; copies NON testées en jeu |
| `social_client.py` | 449 | pklab-net | porté | `pklab-net` ; comparé à Python par le sous-agent, 0 écart ; branché dans l'application |
| `social_coop.py` | 557 | pklab-relay | porté | réponses et base identiques à Python (rejoué par l'orchestrateur) ; NON déployé |
| `social_crash.py` | 95 | pklab-relay | porté | réponses et base identiques à Python (rejoué par l'orchestrateur) ; NON déployé |
| `social_messages.py` | 164 | pklab-relay | porté | réponses et base identiques à Python (rejoué par l'orchestrateur) ; NON déployé |
| `social_progress.py` | 179 | pklab-relay | porté | réponses et base identiques à Python (rejoué par l'orchestrateur) ; NON déployé |
| `social_relay.py` | 722 | pklab-relay | porté | réponses et base identiques à Python (rejoué par l'orchestrateur) ; NON déployé |
| `soul_link.py` | 210 | pklab-net | porté | `pklab-net` ; comparé à Python par le sous-agent, 0 écart ; branché (`soul.rs`) ; starters liés puis couple perdu vus en vraie fenêtre sur Émeraude et Platine, autre joueur simulé ; captures réelles NON testées |
| `tracker.py` | 861 | pklab-live | porté | journal porté hors Soul Link ; identique à Python et aux ponts Lua à mémoire égale (2G/3G) ; branché dans l'application ; suivi Soul Link porté (`tracker/soul.rs`), 200 parties simulées identiques à Python |
| `ui_backgrounds.py` | 214 | pklab-app | porté | `screens.rs` : image prise dans le jeu toutes les 20 s, images sombres ou unies refusées ; essayé en vraie fenêtre ; capture d'une fenêtre externe sans objet |
| `updater.py` | 494 | pklab-update | porté | 161 scénarios contre Python : 145 identiques, 16 écarts voulus ; 115 arrêts forcés sans mélange ; passage exe Python vers Rust essayé avec une application Rust simulée, puis avec le vrai exe : 1.1.0 vers 1.1.1, version qui plante remise à 1.1.0, Python 1.0.7 vers Rust (serveur local) ; vrai GitHub, Linux et Windows 10 NON testés |
| `win_notify.py` | 67 | pklab-app | porté | `win.rs` (zone de notification, 15 s), `routes.rs` (textes coupés à 63 et 255) ; relu face à Python, notification réelle NON vue |
