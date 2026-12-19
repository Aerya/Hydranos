# Hydranos : fork de développement

Ce dépôt est un fork de [Hydranos de Kheopsian](https://github.com/Kheopsian/Hydranos). La [documentation du projet d'origine](https://github.com/Kheopsian/Hydranos#readme) présente Hydranos, son installation et ses réglages communs aux deux versions.

## Fonctionnalités propres à ce fork

- **[Identité du client par moteur](docs/CLIENT-IDENTITY.md)** : Chaque moteur local peut se présenter comme Hydranos ou comme une version de qBittorrent de votre choix. L'interface affiche l'identité active et signale les changements qui nécessitent un redémarrage.
- **[Passerelle vers un Gluetun existant](packaging/gluetun-gateway/README.md)** : Faites passer un moteur par le VPN d'un conteneur Gluetun déjà en service, sans importer son profil VPN. Les autres moteurs conservent leur propre routage. La passerelle gère aussi le DNS du tunnel et le port entrant.
- **Stockage dans le bandeau** : Consultez l'espace libre et le taux d'occupation de vos disques depuis tous les onglets. Dans "Config" → "Stockage", choisissez les volumes visibles et donnez-leur un nom. Ces préférences sont enregistrées dans le navigateur.
- **Résumé des alertes trackers** : L'onglet "Trackers" distingue les problèmes de connexion des alertes qui demandent une intervention, comme une passkey refusée. Les compteurs indiquent le nombre de trackers distincts concernés et excluent les trackers masqués ou mis en sourdine.

Les estimations DHT BEP 33 traitent les réponses à leur arrivée. Chaque requête attend son propre réveil, sans relancer les autres requêtes en attente.

## Contributions intégrées au projet d'origine

[Mes contributions à Hydranos sur GitHub, ouvertes et fermées](https://github.com/Kheopsian/Hydranos/pulls?q=is%3Apr+author%3AAerya)
