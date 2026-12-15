# Relais social PKLab

Le relais conserve les codes amis, les groupes et les messages dans une base SQLite. Chaque installation de PKLab crée une identité locale à l’activation du mode social. Les amis utilisent la même adresse de relais.

## Essai sur une machine

Démarrer le relais avec Python 3.10 ou plus récent. La commande ne demande aucune dépendance Python externe.

```sh
python app/social_relay.py --db pklab-social.sqlite3 --port 8790
```

Démarrer PKLab avec la variable d’environnement **PKLAB_SOCIAL_RELAY** réglée à **http://127.0.0.1:8790**, puis choisir un pseudo dans **Amis**. Cet essai utilise un profil distinct si **PKLAB_SOCIAL_CONFIG** désigne un autre fichier.

## Accès par Internet

Exécuter le relais comme un service en arrière-plan sur un hôte, avec la base SQLite dans le répertoire de données privé du service. Configurer un proxy HTTPS pour transmettre **POST /v1/social** à **127.0.0.1:8790**. Conserver l’en-tête **Authorization** et appliquer des limites de requêtes au proxy. Les ports internes restent liés à la boucle locale. Pour activer le transport WebSocket de la coop, installer la dépendance `websockets` (version 16 sous Python 3.10), ajouter `--stream-port 8791` au lancement et transférer `/v1/coop-stream` vers `127.0.0.1:8791` via le même proxy HTTPS. Conserver les en-têtes `Authorization` et `X-PKLab-Coop`. Le parcours Amis existant reste disponible sur `/v1/social`.

PKLab utilise **https://social.pklab.fr** par défaut. Pour un build de test, la variable **PKLAB_SOCIAL_ENDPOINT_FILE** indique aux scripts de compilation un fichier nommé **social_endpoint.txt** contenant l’URL du relais sur une seule ligne. Les joueurs choisissent seulement leur pseudo. Les profils déjà activés gardent leur relais initial et les codes restent propres à sa base.

Un profil local se trouve dans le dossier **PKLabSocial** des données utilisateur. Sauvegarder le fichier **profile.json** et la base du relais pour garder les identités et les groupes. Le fichier du profil donne accès à l’identité de l’utilisateur. Le relais peut lire les messages et les données de présence qu’il reçoit.

Un groupe peut accueillir 50 membres. Chaque groupe conserve ses 250 derniers messages, dont les 100 derniers sont affichés dans PKLab. Le propriétaire peut remplacer son code d’invitation.
