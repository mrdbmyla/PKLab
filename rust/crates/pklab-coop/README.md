# pklab-coop

Coop dans la mémoire du jeu : échanges pendant la partie, partenaires visibles de Blanche 2, position des autres jeux. Le réseau est dans `pklab-net`, l'émulateur dans `pklab-emu`.

**Trois règles**

- Tout ce qui touche la mémoire passe par le fil du jeu, une fois par image. Un échange lancé depuis ce fil se bloque lui-même : l'appeler depuis un autre fil.
- Ne pas mettre le jeu en pause pendant un échange : `Desk::serve` et `Party::frame` doivent continuer à tourner.
- Une erreur `Refused(code)` est à traduire et à afficher. `coop_trade_live_field` veut dire « reviens sur la carte, hors combat ».

## Porte vers la mémoire

```rust
let (door, desk) = door(Duration::from_secs(5));
```

`door` va dans la `Console` des échanges (elle se clone), `desk` reste sur le fil du jeu. À chaque image, après `run_frame` :

```rust
desk.serve(&mut Ram { ram: &mut memory, in_battle });              // DS
let mut call = |text: &str| reader.request(console, text).ok();
desk.serve(&mut Bridge(&mut call));                                // GB, GBA (en GBA, ajouter `now`)
```

- `memory` implémente `pklab_live::nds::MainRam`. Les écritures doivent arriver dans la console avant l'image suivante.
- GBA : appeler `gen3::Reader::frame` à **chaque** image, sinon le lecteur se croit en combat et refuse.
- Une demande abandonnée après le délai n'est jamais exécutée en retard.

## Échanges pendant la partie

Tous les jeux 2G, 3G, 4G, Noir et Blanc, dans `Console::live` de `pklab-net` :

```rust
fn live(&self, game: &str, disk: &[u8]) -> Result<Option<Box<dyn LiveSave>>> {
    let live = live_save::open(&self.door, game, self.party_at(), disk)?;
    Ok(live.map(|live| Box::new(live) as Box<dyn LiveSave>))
}
```

- `party_at` : dernière adresse `found.party_at` du lecteur DS ; `None` en GB et GBA. Elle change à chaque démarrage en 4G : ne pas la garder d'une partie à l'autre.
- `None` en retour : jeu non pris en charge ici. Noir 2 et Blanche 2 passent par `Console::story`.
- Appeler `Trades::resume` à chaque sauvegarde du jeu et à chaque démarrage tant qu'un journal existe.

## Blanche 2

La ROM doit être préparée avant le lancement, et la vérification porte sur la ROM **d'origine** :

```rust
let prepared = bw2_coop_patch::prepare(&rom, folder)?;   // lancer prepared.rom(), le garder en vie
let checked = verified_bw2_rom(&rom)?;                   // Option<Bw2Rom>
let (story, orders) = story(Duration::from_secs(5));     // story -> Console::story, orders -> Party
let mut party = Party::new(field, true, orders);         // field = Field::new(checked)
```

À chaque image, sur le fil du jeu :

| Appel | Effet |
|---|---|
| `party.receive(members, now)` | dernières positions du réseau ; `seat` identifie le joueur |
| `party.frame(ram, now)?` | lit la position, montre les partenaires, exécute l'échange en attente |
| `party.local()` | position à donner à `LocalCoopPose::observe` |
| `party.heads(ram)` | têtes à étiqueter ; `at` va de 0 à 1 sur l'écran du haut ; `near` = assez près pour parler |
| `party.leave(now)` puis `frame` jusqu'à `is_gone(ram)` | retirer les partenaires avant de quitter la coop |

`now` est en secondes et doit suivre les images du jeu. Une erreur de `frame` se note au journal : elle n'arrête pas la partie.

Victoires partagées (`wins`) : portées et comparées à Python, mais **à ne pas brancher**. PKLab les garde désactivées (`SHARE_WINS = False`), et `Party` ne les expose pas.

## Position des autres jeux

- `Place { code: map_code(jeu, carte), x, y, look }.pose()` donne la position à envoyer ; `None` hors carte.
- `partners(joueurs, ici, voisines)` rend les `Partner` à dessiner. `here` est faux s'ils sont ailleurs. `voisines` donne le décalage en cases de chaque carte voisine.
- `Screen` et `Sprite` sont des outils de dessin.

## Marcheur GB et GBA

Une fois par ROM, hors du fil du jeu (7 à 27 ms) : `gb::Overlay::new(generation, &rom)`. Puis à chaque image, après `run_frame` :

```rust
let press = overlay.keys(&mut console, keys, collide, locked);     // touches à envoyer, demande de parler
overlay.frame(&mut console, &mut screen, &shown, map, visible, &mut label);
let here = overlay.place().zip(overlay.look()).map(|(spot, look)| spot.place(game, look));
```

- `map` : `Option<(u8, u8)>`, groupe et carte lus par `pklab-live`. `visible` : faux en combat.
- `links::{map_links, offsets, code}` donne les cartes voisines à passer à `partners`.
- `overlay.heads`, `overlay.zones` et `peer_at(x, y)` comme en DS ; collisions avec `ds::touch::blocked`.
- Les étiquettes passent par-dessus les menus et les dialogues, comme en Python.

## Marcheur DS (Diamant à Blanche)

Une fois par ROM, hors du fil du jeu (0,1 s) : `Sheet::read(&rom)`, `Zones::read(&rom)`, `Overlay::new(sheet)`, `Local::default()`. Puis à chaque image :

```rust
let look = local.look(now, (zone, x, y), || reader.player_gender(&ram, party_at));
let here = Place { code: zones.frame(zone, x, y).code(reader.game.key), x, y, look };   // here.pose() part au réseau
let shown = partners(players, Some(&here), &HashMap::new());
overlay.frame(now, &ram, &mut screen, &shown, Some((x, y, zone)), !in_battle, depth, &mut label);
```

- `visible` (ici `!in_battle`) doit être faux en combat : en Noir et Blanc, la profondeur ne suffit pas à cacher le partenaire.
- `depth` : `None` tant que `pklab-emu` n'a pas `NintendoDs::scene()`. Le partenaire passe alors devant les décors et les menus.
- `overlay.heads` et `overlay.zones` donnent têtes et zones cliquables ; `peer_at(x, y)` répond à un clic ; `ds::touch` dit si un partenaire bloque le passage ou est en face.
- Coût : 0,35 ms par image et par partenaire. Ne copier la RAM qu'une fois par image pour tout le monde : c'est elle qui coûte (2,4 à 5 ms).

## Dialogue, étiquettes, bulles

```rust
let mut runtime = Runtime::new(anywhere);                 // false pour Noir 2 et Blanche 2
let output = runtime.step(&input);                        // une fois par image
while let Some(request) = runtime.take_request() { /* fil réseau, dans l'ordre, une à la fois */ }
runtime.answer(id, result);
let zones = view.show(&mut screen, &content).to_vec();    // DialogueView
runtime.zones = zones;                                    // pour la souris
```

- `Output` : `screen` (à dessiner), `writing` (le joueur tape du texte), `locked` (ne pas envoyer les touches au jeu), `watch`, `notice`.
- Souris : `press_at(x, y)` dans l'écran du jeu, `click(peer)` sur un partenaire.
- Polices lues dans `C:\Windows\Fonts`, **jamais distribuées** : `Fonts::new(&[&tahoma, &seguisym], &[&tahomabd])`. Segoe UI Symbol fournit `✦` et `▏`. Environ 65 ms : une fois, hors du fil du jeu.
- Noms : `Plates::new(...).place(...)`. Jersey ne convient qu'aux noms, pas aux dialogues. La première étiquette coûte 12 ms, la dessiner au chargement.
- Bulles : `Toasts::feed` puis `show`.

## Écarts voulus avec Python

- Dialogue fermé : un choix n'envoie plus rien. Python peut l'envoyer au partenaire suivant.
- Dialogue : mise en page plus serrée en GB et GBA, bulles toujours compactes, réponse réseau mal formée ignorée au lieu de fermer le dialogue.
- 3G : l'emplacement de sauvegarde lu sur le disque est gardé pendant tout l'échange. Python peut relire l'ancien et perdre un Pokémon.
- Rubis et Saphir : le petit bloc s'arrête à 0x890 octets. Python écrit les objets reçus dans la mauvaise poche.

## État des essais

| Quoi | Preuve |
|---|---|
| Échanges de Pokémon, coupure des deux joueurs, reprise | vrai jeu : Or, Argent, Cristal, Rubis, Saphir, Émeraude, Rouge Feu, Vert Feuille, Blanche, Blanche 2 |
| Même essai en Diamant, Platine, SoulSilver | vrai jeu, avec le correctif de `pklab-net` (`replay`) seulement ; sans lui la reprise échoue |
| Un seul joueur coupé, l'autre a sauvegardé | vrai jeu : Cristal, Émeraude |
| Objets et argent | vrai jeu : Cristal, Rubis, Saphir, Émeraude, Rouge Feu ; objet contre argent n'est pas refait après une coupure |
| Marcheur DS | vrai jeu, deux consoles sans réseau : Diamant, Platine, SoulSilver, Blanche ; dessin comparé à Python, 0 pixel d'écart |
| Marche à deux | vrai jeu, Blanche 2 seulement |
| Marcheur GB et GBA | 40 100 images de vrai jeu (8 jeux, partenaires simulés) comparées aux ponts Lua, 0 écart rapporté |
| Dialogue et déroulement | 230 490 actions comparées à Python, 0 écart hors 6 452 choix sur dialogue fermé, corrigés exprès |
| Échanges Blanche 2 par le crochet, lecture de la carte, projection | comparés à Python sur données enregistrées |

**NON testé** : dialogue, étiquettes et bulles en vrai jeu, avec un vrai réseau, une manette ou une souris ; Noir 2 et Noir en vrai jeu, objets et argent en DS, en Or, Argent et Vert Feuille, deux consoles reliées avec le marcheur GB et GBA, surf, vélo et intérieurs avec le marcheur DS, plus de deux joueurs, passage de porte à deux, combat pendant la marche, vrai réseau entre deux PC (le banc utilise le vrai courtier, dans la même machine), `place` et `partner` en vrai jeu, victoires partagées en vrai jeu. Banc : `_3dstest/rust_proto/coop/banc`.

`tests/live_save.rs` saute les sauvegardes absentes de la machine et le dit.
