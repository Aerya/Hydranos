# Hydranos — fork d'Aerya

Ce dépôt est un fork de [Hydranos de Kheopsian](https://github.com/Kheopsian/Hydranos). La [documentation du projet d'origine](https://github.com/Kheopsian/Hydranos#readme) présente Hydranos, son installation et ses réglages communs aux deux versions.

## Fonctionnalités propres à ce fork

- **[Identité du client par moteur](docs/CLIENT-IDENTITY.md)** — Chaque moteur local peut se présenter comme Hydranos ou comme une version de qBittorrent de votre choix. L'interface affiche l'identité active et signale les changements qui nécessitent un redémarrage.
- **[Passerelle vers un Gluetun existant](packaging/gluetun-gateway/README.md)** — Faites passer un moteur par le VPN d'un conteneur Gluetun déjà en service, sans importer son profil VPN. Les autres moteurs conservent leur propre routage. La passerelle gère aussi le DNS du tunnel et le port entrant.
- **IP de sortie partagée** — Les moteurs liés à la même interface avec le même proxy ou tous sans proxy partagent la mesure IPv4 et IPv6 à chaque contrôle. Si aucune adresse ne répond, Hydranos réessaie une fois. Chaque moteur conserve son propre port.
- **[Moteurs I2P expérimentaux](docs/I2P.md)** — Dédiez un moteur Race ou Hoard à un routeur I2P externe via SAM. Le moteur accepte les fichiers `.torrent` et reste isolé du réseau BitTorrent classique. Si le proxy SAM manque ou si la session est interrompue, le moteur suspend les annonces et les demandes de statistiques aux trackers. Les liens magnet, les flux RSS et les transferts entre nœuds ne sont pas pris en charge sur I2P.
- **Stockage dans le bandeau** — Consultez l'espace libre et le taux d'occupation de vos disques depuis tous les onglets. Dans "Config" → "Stockage", choisissez les volumes visibles et donnez-leur un nom. Ces préférences sont enregistrées dans le navigateur.
- **Résumé des alertes trackers** — L'onglet "Trackers" distingue les problèmes de connexion des alertes qui demandent une intervention, comme une passkey refusée. Les compteurs indiquent le nombre de trackers distincts concernés et excluent les trackers masqués ou mis en sourdine.

L'image Docker du fork est `ghcr.io/aerya/hydranos:latest`.

[Mes contributions à Hydranos sur GitHub, ouvertes et fermées](https://github.com/Kheopsian/Hydranos/pulls?q=is%3Apr+author%3AAerya)
