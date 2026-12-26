# gilrs-core 0.6.8

Source : [crates.io](https://crates.io/crates/gilrs-core/0.6.8), licence Apache-2.0 ou MIT, SHA-256 du paquet `dc7f0ce6237abcc0523f2a5502b1e3fe5802daaae47ac14e166fe49551301ea9`. Copie du cache Cargo sans fichiers internes du cache, `Cargo.lock` ni manifeste non normalisé.

Windows WGI uniquement : l’inventaire déjà lu toutes les 8 ms sert aussi aux connexions et aux retraits. Le premier relevé et les métadonnées doivent réussir avant l’annonce ; en cas d’erreur la tentative reprend au tour suivant. Un inventaire incomplet ne déconnecte personne. Les retraits se font avec le contrôleur conservé et les reconnexions renouvellent son état. Les manettes déjà branchées sont annoncées par événements à la première lecture.

Les abonnements `RawGameControllerAdded` et `RawGameControllerRemoved` restent posés sans rien faire : Windows ne suit les manettes d'un processus que s'il est abonné.

Test simulé : `cargo test -p pklab-app late_pad`. Le test utilise directement la logique d’inventaire de cette copie et simule un premier relevé indisponible, deux manettes, un retrait et une reconnexion.

Limite du banc Windows : en processus de test sans fenêtre active, deux cycles `InputInjector.InitializeGamepadInjection` / `UninitializeGamepadInjection` avec un relevé neutre ont laissé `Gamepad.Gamepads` et `RawGameController.RawGameControllers` à zéro. Un injecteur créé avec succès ne prouve donc pas à lui seul que le branchement est visible. [Conditions de l’API Microsoft](https://learn.microsoft.com/uwp/api/windows.ui.input.preview.injection.inputinjector.initializegamepadinjection).

Pour revenir à la distribution, retirer le patch de `rust/Cargo.toml`, le test qui inclut `inventory.rs`, ce répertoire et actualiser `Cargo.lock` hors ligne.
