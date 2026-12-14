# Relais social PKLab

Le relais conserve les codes amis, les groupes et les messages dans une base SQLite. Chaque installation de PKLab crée une identité locale à l’activation du mode social. Les amis utilisent la même adresse de relais.

## Essai sur une machine

Démarrer le relais avec Python 3.10 ou plus récent. La commande ne demande aucune dépendance Python externe.

```sh
python app/social_relay.py --db pklab-social.sqlite3 --port 8790
```

Dans **Amis** sur la version de PKLab contenant le mode social, utiliser l’adresse **http://127.0.0.1:8790** et choisir un pseudo.

## Accès par Internet

Exécuter le relais comme un service en arrière-plan sur un hôte, avec la base SQLite dans le répertoire de données privé du service. Configurer un proxy HTTPS pour transmettre **POST /v1/social** à **127.0.0.1:8790**. Conserver l’en-tête **Authorization** et appliquer des limites de requêtes au proxy. Le port du relais est lié à la boucle locale.

Communiquer l’adresse HTTPS du relais aux participants. La variable **PKLAB_SOCIAL_RELAY** peut préremplir cette adresse dans PKLab. La régler avant le premier démarrage du mode social. Les codes sont propres à chaque relais.

Un profil local se trouve dans le dossier **PKLabSocial** des données utilisateur. Sauvegarder le fichier **profile.json** et la base du relais pour garder les identités et les groupes. Le fichier du profil donne accès à l’identité de l’utilisateur. Le relais peut lire les messages et les données de présence qu’il reçoit.

Un groupe peut accueillir 50 membres. Chaque groupe conserve ses 250 derniers messages, dont les 100 derniers sont affichés dans PKLab. Le propriétaire peut remplacer son code d’invitation.
