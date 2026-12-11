- Arrêt : départs classiques prioritaires avant I2P ; auto-contrôle de port ignoré pour les pairs I2P. Un blocage SAM ou de marqueur ne provoque plus à lui seul un faux redémarrage ; un magnet échoué ne réserve plus son hash contre un torrent sur l'autre réseau et sa relance est revalidée. Documentation de configuration séparée des rapports de tests conservés dans la PR.

- Chiffrement à chaud fondé sur le réseau du moteur en cours, redémarrage requis après ajout/changement/retrait de SAM, conservation exacte des `.torrent` classiques et compatibilité des trackers `.i2p` derrière un proxy existant. Un marqueur illisible ne bloque plus un moteur classique ; port BEP 10 I2P virtuel 6881 et délai `stopped` de 240 secondes par tracker.

- Gardes I2P limitées au transport et au hash : comportement IPv6 Docker conservé, trackers inutilisables ignorés individuellement, repli classique et ajouts en attente sous kill switch/Gluetun maintenus. Les lignes de moteurs supprimés ne créent plus de conflit réseau ; marqueur écrit par fichier temporaire et renommage, verrou par hash résistant aux paniques, refus explicite de `i2p://unavailable`.

- Frontière I2P partagée avant DNS et ajout, séparation persistante au redémarrage, refus des magnets/RSS/transferts inter-nœuds I2P non pris en charge et de la répartition mixte. Les admissions SOCKS saturées attendent ; état SAM perdu visible dans la santé, identifiants Base64/b32 unifiés, limite par destination et scrape I2P de 210 secondes.

- Blocage des moteurs à SAM public ou invalide avec kill switch, refus du speedtest iperf3 I2P et restauration dans le moteur source des graduations interrompues dont les moteurs ont changé de réseau.

- Adaptateurs I2P : reprise après erreur d’acceptation SOCKS, 16 places de handshake réservées aux trackers sur 128 et signalement des ponts SAM publics comme non protégés.

- Le drain exclut les graduations I2P/réseau classique impossibles avant de décider une suppression. `hydranos-update` refuse une sortie Internet via un moteur I2P. Normalisation de `i2p_sam` à la lecture et délai de 5 secondes pour un handshake SAM silencieux.

- Les sondes Internet du contrôle réseau ignorent les moteurs I2P, avec ou sans kill switch. Un timeout de résolution SAM échoue pour la requête concernée sans fermer la session ni les connexions existantes ; les réponses tardives sont lues avant la requête suivante.

- Refus des mappings UPnP/NAT-PMP pour les moteurs I2P, même avec `auto_port_forward` : les connexions passent exclusivement par SAM. Quatre transferts synthétiques Java I2P/i2pd vérifiés sur le réseau public dans les deux sens ; limites de reprise documentées.

- Synchronisation des 15 commits amont du 8 décembre 2026 : annonces et régulation par tracker, limites de partage, métadonnées, sécurité des filtres IP et installation système. Ajouts propres au fork conservés.

- Affichage des capacités physiques par volume de données dans le bandeau, avec regroupement des bind mounts et état indisponible explicite.
- Classement des erreurs de tracker sur le message réel, sans interpréter les mots et numéros contenus dans son URL d’annonce.
- Tri mémorisé des colonnes trackers et alertes de connexion détaillées par moteur, avec priorité de gravité indépendante de l'ordre des moteurs.
- Correction du filtrage du bridge Docker interne dans la passerelle Gluetun ; test isolé reproduisant le blocage, la coupure du VPN et la recréation de Gluetun.

- Synchronisation amont 4.12.0 et mise à jour de `serde_json` vers 1.0.157 (RUSTSEC-2026-0649).

- Moteurs Race/Hoard I2P via un routeur SAM externe : création depuis la WebUI, annonces et pairs I2P, refus du repli direct et séparation des moteurs classiques. Support expérimental ; validation réseau et limites détaillées dans `docs/I2P.md`.

- Dépôt de fichiers `.torrent` sur toute la WebUI, aperçu local et choix explicite du moteur avant validation de l’ajout.

- Passerelle Gluetun externe par moteur : contrôleur réseau isolé, DNS lié à l’interface, redirection TCP/UDP et reprise après recréation de Gluetun, sans seconde instance Hydranos.


- Identité Hydranos ou qBittorrent configurable par moteur local dans `/#config`, avec validation, affichage de l’identité active et application après redémarrage.
- Actualisation de la liste après les ajouts externes : le flux transmet les changements de bibliothèque et la WebUI relit la page filtrée, y compris après saturation du relais.
- Publication Docker depuis Aerya/Hydranos vers `ghcr.io/aerya/hydranos`.
