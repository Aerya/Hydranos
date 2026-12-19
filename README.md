# Hydranos — fork d'Aerya

Ce dépôt est un fork de [Hydranos de Kheopsian](https://github.com/Kheopsian/Hydranos). La [documentation du projet d'origine](https://github.com/Kheopsian/Hydranos#readme) présente Hydranos, son installation et ses réglages communs aux deux versions.

## Fonctionnalités propres à ce fork

- **[Identité du client par moteur](docs/CLIENT-IDENTITY.md)** — Chaque moteur local peut se présenter comme Hydranos ou comme une version de qBittorrent de votre choix. L'interface affiche l'identité active et signale les changements qui nécessitent un redémarrage.
- **[Passerelle vers un Gluetun existant](packaging/gluetun-gateway/README.md)** — Faites passer un moteur par le VPN d'un conteneur Gluetun déjà en service, sans importer son profil VPN. Les autres moteurs conservent leur propre routage. La passerelle gère aussi le DNS du tunnel et le port entrant.
- **Stockage dans le bandeau** — Consultez l'espace libre et le taux d'occupation de vos disques depuis tous les onglets. Dans "Config" → "Stockage", choisissez les volumes visibles et donnez-leur un nom. Ces préférences sont enregistrées dans le navigateur.
- **Résumé des alertes trackers** — L'onglet "Trackers" distingue les problèmes de connexion des alertes qui demandent une intervention, comme une passkey refusée. Les compteurs indiquent le nombre de trackers distincts concernés et excluent les trackers masqués ou mis en sourdine.

Les estimations DHT BEP 33 traitent les réponses à leur arrivée. Chaque requête attend son propre réveil, sans relancer les autres requêtes en attente.

## Contributions intégrées au projet d'origine

- **[Moteurs I2P expérimentaux](docs/I2P.md)** — Un moteur Race ou Hoard peut utiliser un routeur I2P externe via SAM. Il suspend les annonces et les demandes de statistiques aux trackers si la session SAM est interrompue.
- **IP de sortie partagée** — Les moteurs liés à la même interface et utilisant le même proxy, ou tous sans proxy, partagent la mesure IPv4 et IPv6. Chaque moteur conserve son propre port.

## Synchronisation du fork

Le [workflow de synchronisation](https://github.com/Aerya/Hydranos/actions/workflows/sync-upstream.yml) tente de fusionner la branche `main` du projet d'origine tous les trois jours. Pour lancer la synchronisation immédiatement, cliquez sur "Run workflow" et sélectionnez `main`. En cas de conflit, le workflow ouvre une PR en brouillon sur le fork, mentionne son propriétaire et liste les fichiers concernés. Les tests de la fusion disposent uniquement de droits de lecture. En cas de conflit ou d’échec des tests, `main` reste inchangée. [Détails de la synchronisation](docs/FORK-SYNC.md).

L'image Docker du fork est `ghcr.io/aerya/hydranos:latest`.

[Mes contributions à Hydranos sur GitHub, ouvertes et fermées](https://github.com/Kheopsian/Hydranos/pulls?q=is%3Apr+author%3AAerya)
