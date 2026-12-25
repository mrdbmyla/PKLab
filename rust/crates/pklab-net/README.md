# pklab-net

Réseau côté joueur de PKLab : compte, amis, coop, spectateur, Soul Link, échanges, rapports de plantage. Ni fenêtre, ni dessin, ni lecture de la mémoire du jeu : l'application les fournit par des traits.

**Trois règles**

- Les appels réseau bloquent : jamais sur le fil de l'interface.
- `Error::Refused(code)` porte un code à traduire (`coop_trade_no_space`, `unavailable`…). Les autres erreurs (`Invalid`, `Storage`, `Crash`) sont des pannes.
- Ne pas activer `horloge-essai` dans l'application : cette option est réservée aux bancs.

## Client et amis

```rust
let client = Arc::new(SocialClient::new(resources));
let state = client.request(&Dict::new().with("action", "status"), snapshot, journal)?;
```

Un seul client pour toute l'application. `resources` est le dossier qui contient `data`. `PKLAB_SOCIAL_RELAY` change de relais ; absent **ou vide**, c'est le vrai relais. Sans inscription, la réponse est `{ok, ready: false}`.

| Domaine | `action` de `request` |
|---|---|
| Compte | `setup`, `status`, `sync`, `set_avatar`, `delete_account` |
| Amis | `add_friend`, `accept_friend`, `remove_friend`, `block`, `unblock`, `report`, `send_dm` |
| Salons | `create_room`, `join_room`, `leave_room`, `rotate_invite`, `send` |
| Progression | `share_team`, `progress_settings`, `set_badges`, `share_shiny` |
| Défis | `create_challenge`, `join_challenge`, `close_challenge` |
| Réglages coop | `coop_cap`, `coop_name_color`, `coop_soul_plan`, `coop_soul_rules` |

`seen()` rend le dernier état connu (moi, amis, messages, spectateurs). C'est un verrou : copier et relâcher aussitôt.

## Coop

`coop_request(action, CoopRequest { session, peer, ..Default::default() })` gère la partie : `coop_create`, `coop_list`, `coop_invite`, `coop_join`, `coop_state`, `coop_kick`, `coop_close`, `coop_checkpoint`, `coop_saved`, `coop_live_win`. Puis, pour chaque lien :

```rust
let exchange = client.coop_transport(link)?;
let options = Options { stream: Some(exchange.stream()?), ..Default::default() };
let relay: Relay = Arc::new(move |data| exchange.call(data));
let mut movement = AutomaticMovement::new(link, host, relay, options)?;
let partner = movement.exchange(sequence_now(), pose, in_battle, watching)?;
```

- `host` est la valeur `offer` du lien. UDP, WebSocket ou HTTPS est choisi seul ; `route()` dit lequel.
- `connected()` devient faux après 1,5 s de silence. `wait_for_host(limite)` bloque.
- `LocalCoopPose` prépare la position à envoyer, `PartnerPosition` lisse celle du partenaire.

## Spectateur

`BattleSpectator::new(client, stage)`. Le trait `Stage` fournit les liens, le numéro du combat, l'équipe et l'image.

- Appeler `sync()` à chaque tour de boucle (il se limite à une fois par 500 ms), puis `take_notices()`.
- `open_viewer(peer, order)` rend une vue. Appeler `pull(seq)` en continu : il attend 350 ms au plus, et la vue se ferme après 2,5 s sans appel.
- `room_chat` et `send_group` servent au chat ; `send_group` attend jusqu'à 2,5 s.
- Ami hors de la partie : `watch_friend(peer)`, puis `BattleViewer::new` avec `coop_battle_connection(link, "watch")`.

## Soul Link

`SoulLink::new(client, tracker, session, lang)`. Le trait `Tracker` relie au suivi des rencontres. Appeler `pulse(état coop)` à chaque tour (synchronisation toutes les 1,5 s), puis `take_notices()`. `menu(action, starter, data)` accepte `state`, `join`, `leave`, `starter`, `team`, `fix`.

## Échanges

```rust
let files = TradeFiles::new(&base.join("coop-trades"), resources);
let trades = Trades::new(client, console, files);
trades.menu(&Dict::new().with("action", "trade_state").with("session", session).with("peer", peer))?;
```

Actions : `trade_begin`, `trade_state`, `trade_inventory`, `trade_offer`, `trade_prepare`, `trade_cancel`, `trade_resolve`.

- **Avant de lancer un jeu ou d'éditer une sauvegarde** : si `trades.files.pending(save)?` rend un journal, le passer à `resume(&mut record)`. Tant que `pending` rend un journal, ne pas toucher à la sauvegarde.
- Ne jamais effacer un journal soi-même : c'est lui qui évite perte et duplication.
- À écrire dans l'application : `Console` (sauvegardes, jeu occupé), `LiveSave` et `LiveStory` (mémoire du jeu). `apply` doit tout écrire ou tout annuler.
- `LiveSave::snapshot` doit montrer la partie **en cours** : garder l'emplacement de sauvegarde actif et refaire ses sommes de contrôle. En Rubis et Saphir, le petit bloc s'arrête à 0x890 octets. Une mémoire qui cache l'échange est refusée (`coop_trade_live_field`) avant l'accord.
- **Adresses mobiles** : la 4G déplace la partie à chaque démarrage, la 3G (sauf Rubis et Saphir) déplace ses blocs pendant le jeu. Ouvrir un `LiveSave` neuf à chaque appel ; le journal traduit ses adresses. `apply` doit revérifier l'emplacement et les anciens octets dans la même étape du jeu.
- `LiveSave::session` devrait rendre un identifiant tiré à chaque démarrage du jeu (comme `LiveStory::token`). Sans lui, seul le temps de jeu prouve qu'une partie est revenue en arrière : l'argent, les objets et les dons ne sont alors refaits que s'il est encore plus petit qu'au moment de l'échange.
- **Appeler `resume` régulièrement tant que `pending` rend un journal.** `savePending` sans `liveError` : le joueur doit sauvegarder. Avec `liveError` : l'échange n'a pas pu être vérifié ou refait ; afficher ce code et réessayer.
- Un échange 3G bloqué par la version Python (`applied` vrai, `changes` vide) est refait une seule fois par `resume`, hors combat, si le Pokémon proposé est toujours à sa place. Sinon rien n'est écrit et l'échange reste en attente.
- En jeu, hors Noir 2, un don sans retour exige une place dans **l'équipe** ; sinon `coop_trade_no_space`. C'est la règle de la version Python.

## Rapports de plantage

```rust
let reporter = Arc::new(Reporter::new(base, client, || VERSION.to_string()));
reporter.install();
```

Désactivé tant que le joueur n'a pas accepté : `set_enabled(&Value::Bool(true))`, gardé dans `crash-setting.json`. `install()` capte les paniques ; `submit(kind, message, stack)` envoie le reste en arrière-plan.

## Fermeture

1. `SoulLink::close()`.
2. `BattleSpectator::close()` et `close()` sur chaque vue.
3. `AutomaticMovement::close()`, ou simplement le lâcher.

Un échange interrompu reprend au lancement suivant grâce à son journal.

## Limites

Mémoire du jeu simulée par un fichier dans les bancs : **NON testé en jeu**. Bancs dans `rust/oracle` : `net_*.py`, et `coupes.py` pour les coupures. Ils refusent toute adresse hors de la machine.
