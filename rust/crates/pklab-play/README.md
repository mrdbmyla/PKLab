# pklab-play

Moteur de partie de PKLab : fait tourner un jeu, le lit en direct, gère touches, son, sauvegarde et chasse shiny ×4. Ni fenêtre ni HTTP.

## Une partie

```rust
let cartridge = Cartridge::open(rom, consoles)?;           // .gb .gbc .gba .nds .3ds .cci .cxi ; consoles = dossier privé des 3DS
let game = Game::start(&cartridge, Some(&save))?;          // save = fichier .sav, créé au besoin
speakers.play(Some(game.track()));
controls.aim(vec![game.keys()]);
game.close()                                               // Err(Lost { error, data }) : la sauvegarde n'a pas pu être écrite
```

`Game` se comporte comme un `Link` (copiable, utilisable depuis tout fil) :

| Besoin | Appel |
|---|---|
| Image | `image()` → `Arc<Image>` : `number`, `width`, `height`, `pixels` (octets R, G, B, 255 en mémoire) ; DS 256×384, 3DS 400×480 (bas à partir de x = 40), écran du haut puis du bas |
| Vitesse, pause | `set_speed(Speed::Times(n))` ou `Speed::Unlimited`, pas proposés dans `Speed::STEPS` ; `set_paused(bool)` |
| Écran tactile | `set_touch(Some((x, y)))`, coordonnées 0-255 et 0-191 de l'écran du bas (3DS : 0-319 et 0-239) |
| Veille DS | `set_lid_closed(bool)`, `is_sleeping()` |
| État rapide | `save_state_file(path)`, `load_state_file(path)` ; en mémoire : `state()`, `load_state(octets)` |
| Mémoire (échanges, coop) | `read(adresse, longueur)` ; `swap(Vec<Edit>)` écrit tout ou rien, seulement si les anciens octets sont encore là |
| Mesures | `stats()` : images jouées, écarts entre images, `percentile(0.99)` |
| Arrêt | `is_stopped()` ; un état rapide valide relance la console |

`events()` rend et vide les nouvelles, **à lire régulièrement** :

- `Saved` : fichier écrit. Or, Argent et Cristal écrivent aussi leur mémoire de travail pendant le jeu : ne pas en faire un message « partie sauvegardée » ; `Recreated` : le fichier avait disparu, il est recréé ;
- `Conflict(copies)` : le fichier avait été changé ailleurs, l'autre version est gardée dans `copies` ;
- `SaveFailed(erreur)` : écriture impossible, à montrer au joueur ; un nouvel essai suit ;
- `StateBackup(copie)` : l'état chargé remplace une sauvegarde différente, l'ancienne est dans `copie` ;
- `Trouble(erreur)` : la console 3DS n'a pas pu écrire ou a perdu la carte graphique, à montrer au joueur ;
- `Stopped(raison)` : le jeu s'est arrêté, la sauvegarde a déjà été vidée sur le disque.

3DS : le fichier donné (`…\data\00000001\main` d'Azahar) reste la référence. Au démarrage il remplace la copie de la console (`consoles\1\user\savedata`, l'ancienne va dans `savedata-secours`) ; chaque sauvegarde validée par le jeu y est réécrite. Fichier absent = nouvelle partie. Les données extra d'Azahar (`extdata`) ne sont pas reprises. Sans carte Vulkan, un `Trouble` prévient que le jeu sera très lent. Le stick est `key::STICK_*` ; sur les autres consoles, il devient la croix.

Un seul `Game` par fichier `.sav`. Fermer la partie avant que l'éditeur ne modifie ce fichier.

## Lecture en direct et actions

```rust
let station = Station::new(base, fetch, log).with_rom(rom).with_folders(dossiers);
let live = Live::start(&game, State::new(Tracker::new(base)), Box::new(station), setup, &base.join("multi_exp.json"))?;
live.output()                                              // JSON de /pokemon_battle_data.json, None avant la première lecture
```

- `fetch` : télécharge une adresse, `Ok(None)` si elle n'existe pas. Les chances de capture viennent de `pklab_rom::capture`.
- `Setup` : fiche, table des types, seuil shiny, types modifiés, saison, proportions. Modifiable à chaud par `set_up(|setup| …)`.
- `with_state(|state| …)` : carte (`bundle`, `place`), journal (`tracker`), combat (`in_battle`). Ne pas y appeler d'autre méthode de `Live`.
- Actions : `heal()`, `give(Cheat::{MasterBall, RareCandy, Money, Repel})`, `toggle_exp_all()`, `exp_all()`. Les erreurs sont en français, prêtes à afficher.
- `follow(&link)` : la lecture passe à une autre partie.

## Touches

`Controls::new(keymap)`, puis `key(code, appuyé)` avec le code Windows de la touche (= `event.keyCode`). `aim(vec![…])` choisit la ou les parties servies.

- `set_typing(true)` tant qu'une zone de texte a le focus : clavier et manette sont ignorés et tout est relâché.
- `release_all()` quand la fenêtre perd le focus.
- Réglages du joueur : `Keymap::load_melonds("melonDS.toml")`, `Keymap::load_mgba("config.ini")`.
- `Pads::start(controls.clone())` lit les manettes jusqu'à sa destruction ; sinon `controls.pad(masque)`.

## Son

`Speakers::open()` ouvre la sortie de Windows et suit ses changements ; sans périphérique, le jeu continue. `Speakers::silent()` ne produit **aucun son** : à utiliser dans tous les tests. Par partie : `track().set_muted(bool)`, `set_volume(0.0..=1.0)`. Muet à ×100 et en illimité.

## Chasse shiny ×4

```rust
let hunt = Hunt::start(game, &cartridge, seuil, Some(&base.join("shiny4_hasard.json")))
    .map_err(|(game, erreur)| …)?;                         // en cas d'échec, la partie revient intacte
controls.aim(hunt.keys());
live.follow(&hunt.links()[0]);
```

- `links()` : les 4 parties (images, vitesses…) ; `reload()` : recommence depuis l'état de départ avec un nouveau hasard ; `status()` : ce que chacune voit ; `notes()` : lignes de journal.
- Au premier shiny confirmé, sa partie est gardée seule (`keep_found(false)` pour l'empêcher) ; `keep(i)` la choisit à la main.
- `status().kept` devient `Some(i)` : reprendre la partie avec `take_kept()`, puis refaire `aim`, `follow` et `speakers.play`.
- F1 (recommencer), clignotement de la fenêtre et grille des 4 images : à la charge de l'application.
- `quit()` abandonne et rend la partie d'origine, là où elle était.

Le fichier du joueur n'appartient qu'à la partie d'origine, puis à la partie gardée. Les autres n'ont aucun fichier.
