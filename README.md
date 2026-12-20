# Hydranos : fork de développement

Ce dépôt est un fork de [Hydranos de Kheopsian](https://github.com/Kheopsian/Hydranos). La [documentation du projet d'origine](https://github.com/Kheopsian/Hydranos#readme) présente Hydranos, son installation et ses réglages communs aux deux versions.

## Fonctionnalités propres à ce fork

- **[Identité du client par moteur](docs/CLIENT-IDENTITY.md)** : Chaque moteur local peut se présenter comme Hydranos ou comme une version de qBittorrent de votre choix. L'interface affiche l'identité active et signale les changements qui nécessitent un redémarrage.
- **[Passerelle vers un Gluetun existant](packaging/gluetun-gateway/README.md)** : Faites passer un moteur par le VPN d'un conteneur Gluetun déjà en service, sans importer son profil VPN. Les autres moteurs conservent leur propre routage. La passerelle gère aussi le DNS du tunnel et le port entrant.
- **Stockage dans le bandeau** : Consultez l'espace libre et le taux d'occupation de vos disques depuis tous les onglets. Dans "Config" → "Stockage", choisissez les volumes visibles et donnez-leur un nom. Ces préférences sont enregistrées dans le navigateur.
- **Volume envoyé** : La colonne "Envoyé" de Hoard et Race affiche le volume cumulé par torrent. Cliquez sur son en-tête pour trier la liste.
- **Recherche dans Hoard** : Combinez des mots du nom du torrent, de la catégorie, des tags et du domaine du tracker principal. Cochez "Inclure les fichiers" pour chercher aussi dans les chemins d'origine et les fichiers renommés. Cette option est désactivée par défaut. Par exemple, "films favoris mkv" peut trouver un fichier MKV de la catégorie Films portant le tag Favoris. Chaque mot doit correspondre. La recherche par hash reste disponible.
- **Filtres repliables** : Cliquez sur "Erreurs de tracker", "Trackers", "Catégories" ou "Tags" pour replier le groupe. Le navigateur garde ce choix et un point signale les filtres actifs.
- **Alertes trackers** : Cliquez sur "À corriger" ou "Connexion" pour voir les trackers concernés. "Tous les trackers" rétablit la liste. Les compteurs excluent les trackers masqués ou en sourdine. En cas de double alerte, "À corriger" est prioritaire. Cliquez sur le détail des erreurs puis sur "Afficher les torrents" pour retrouver les erreurs en cours sur le moteur Hoard concerné. Les alertes couvrent la dernière heure et le dernier contrôle IPv4/IPv6. Une erreur résolue ou un écart d'adresse peut donc ne correspondre à aucun torrent en erreur.

Les estimations DHT BEP 33 traitent les réponses à leur arrivée. Chaque requête attend son propre réveil, sans relancer les autres requêtes en attente.

## Contributions intégrées au projet d'origine

[Mes contributions à Hydranos sur GitHub, ouvertes et fermées](https://github.com/Kheopsian/Hydranos/pulls?q=is%3Apr+author%3AAerya)
