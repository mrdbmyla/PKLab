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
- `Screen` et `Sprite` sont des outils de dessin. Il n'y a **pas encore** de marcheur pour ces jeux.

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
| Même essai en Diamant, Platine, SoulSilver | échange OK en vrai jeu ; reprise après coupure : attend le correctif de `pklab-net` (`replay`) |
| Marche à deux | vrai jeu, Blanche 2 seulement |
| Dialogue et déroulement | 230 490 actions comparées à Python, 0 écart hors 6 452 choix sur dialogue fermé, corrigés exprès |
| Échanges Blanche 2 par le crochet, lecture de la carte, projection | comparés à Python sur données enregistrées |

**NON testé** : dialogue, étiquettes et bulles en vrai jeu, avec un vrai réseau, une manette ou une souris ; Noir 2 et Noir en vrai jeu, objets et argent en vrai jeu, un seul joueur coupé, plus de deux joueurs, passage de porte à deux, combat pendant la marche, vrai réseau entre deux PC (le banc utilise le vrai courtier, dans la même machine), `place` et `partner` en vrai jeu, victoires partagées en vrai jeu. Banc : `_3dstest/rust_proto/coop/banc`.

`tests/live_save.rs` saute les sauvegardes absentes de la machine et le dit.
