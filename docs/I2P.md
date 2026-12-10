# Moteurs I2P

Hydranos peut dédier un moteur Race ou Hoard à I2P. Le routeur I2P est externe : Hydranos se connecte à son pont SAM 3.1, sans installer ni configurer le routeur. Le support reste expérimental ; des transferts entre Java I2P et i2pd ont été vérifiés sur le réseau public avec des données synthétiques.

## Création

Dans "Nœuds" > "Ajouter un moteur", choisir le rôle Race ou Hoard puis le réseau "I2P uniquement (SAM, expérimental)". Renseigner l'adresse IP et le port SAM, par exemple `127.0.0.1:7656`, puis redémarrer Hydranos. Le port du moteur reste un identifiant de configuration unique ; aucun port BitTorrent TCP/UDP n'est ouvert sur l'hôte pour ce moteur.

Le pont SAM doit être activé sur un routeur I2P existant et joignable depuis Hydranos. Dans un conteneur, `127.0.0.1` désigne le conteneur lui-même : utiliser l'adresse IP privée accessible du routeur si celui-ci est ailleurs. SAM n'est pas chiffré sur le réseau local et ne doit pas être publié sur Internet. Cette première version utilise SAM sans authentification ni TLS.

Exemple de configuration pour deux moteurs dédiés :

```toml
[[engine]]
name = "i2p-race"
role = "race"
[engine.session]
listen_port = 16473
i2p_sam = "127.0.0.1:7656"

[[engine]]
name = "i2p-hoard"
role = "hoard"
[engine.session]
listen_port = 16474
i2p_sam = "127.0.0.1:7656"
```

Sélectionner explicitement le moteur I2P lors de l'ajout d'un `.torrent`, ou lui affecter une catégorie. Sans sélection, les règles habituelles d'Hydranos restent applicables : le moteur par défaut ne devient pas I2P. Les magnets I2P ne sont pas pris en charge : ils sont refusés avant toute découverte réseau ; fournir un fichier `.torrent`. Pour la graduation Race vers Hoard, choisir une catégorie de destination affectée au Hoard I2P. Les copies, déplacements locaux et graduations entre I2P et un moteur classique sont refusés.

## Réseau et isolation

Chaque moteur conserve une seule session SAM et une destination temporaire, partagées entre ses annonces et ses connexions entrantes/sortantes. Race I2P et Hoard I2P peuvent utiliser le même routeur tout en ayant des sessions distinctes. Limiter le nombre de moteurs I2P : chaque session consomme des tunnels sur le routeur.

- Aucun mapping UPnP/NAT-PMP n'est demandé à la passerelle locale pour un moteur I2P, même avec `auto_port_forward` activé. Ses pairs passent par SAM et ne nécessitent aucun port Internet BitTorrent.
- Les annonces HTTP/HTTPS visent exclusivement des hôtes `.i2p`, y compris `.b32.i2p`. Elles utilisent la destination publique complète du moteur dans `ip=`, pas l'adresse IP de l'hôte. Aucun DNS I2P n'est demandé au résolveur de l'hôte.
- Les réponses compactes contiennent des hashes de destination de 32 octets ; les réponses non compactes peuvent fournir une destination Base64 avec ou sans `.i2p`. Les ports de pairs sont ignorés, conformément au protocole I2P.
- DHT classique, PEX classique, découverte LAN, uTP, trackers UDP, webseeds, relais PROXY v2 et redirection de ports sont désactivés pour ces moteurs, même si leur profil Race/Hoard les active. Les réglages VPN/proxy hérités ne remplacent pas SAM.
- Les tests d'IP de sortie Internet et les deux sondes par moteur du contrôle réseau sont ignorés pour ces moteurs. Le tableau des moteurs et la configuration indiquent SAM et l'état de sa session.
- Une erreur de démarrage laisse le moteur hors ligne. Une coupure de la session SAM ferme ses flux et bloque les nouvelles annonces/connexions. Redémarrer Hydranos une fois le routeur rétabli ; aucune reconnexion directe n'est tentée.

Un adaptateur SOCKS authentifié, limité à la boucle locale et aux destinations I2P, permet aux piles HTTP et BitTorrent existantes d'utiliser la même session SAM. Les adresses `fd…` employées en interne sont des identifiants de pairs, pas des adresses IPv6 à joindre. Les autres moteurs conservent leurs propres routes.

## Limites de cette première version

Pas de mode mixte I2P/Internet, de DHT I2P, de `i2p_pex`, de trackers UDP I2P ni de destination persistante entre redémarrages. Les liens sans tracker ne peuvent donc pas découvrir leurs pairs. MSE/RC4 et l'extension optionnelle BEP 6 "allowed fast" sont désactivés sur I2P ; le chiffrement du transport est fourni par I2P lui-même. Les noms de tracker sous forme de destination Base64 complète ne sont pas pris en charge ; employer leur nom `.i2p` ou `.b32.i2p`.

L'isolation décrite concerne le trafic BitTorrent des moteurs I2P. Les flux du démon (RSS, téléchargement d'un fichier `.torrent` depuis une URL, mises à jour, webhooks) continuent de suivre la configuration de sortie du démon. Un moteur I2P ne peut pas servir de sortie Internet au démon. Les transferts de nœud à nœud impliquant I2P ne sont pas pris en charge et sont refusés. Les règles RSS ciblant un moteur I2P sont également refusées ; ajouter directement le fichier `.torrent`.

Tests locaux : pont SAM simulé, annonces, formats de pairs, transport bidirectionnel, réception, isolation entre sessions, refus des destinations classiques et coupure. Ils complètent les essais réels ci-dessous.

Essais réels du 10 décembre 2026 : quatre transferts de données synthétiques, vérifiés par SHA-256, entre i2pd 3.0.0 (0.9.71) et Java I2P 2.14.1-2, dans les deux sens. Les trackers de test utilisaient des réponses compactes et non compactes. Les routeurs communiquaient via le réseau I2P public avec une sortie directe, sans VPN supplémentaire. Il n'est pas nécessaire de chercher un torrent public : un fichier synthétique et un tracker SAM contrôlé suffisent à vérifier ce chemin.

La capture initiale a révélé des requêtes NAT-PMP/SSDP inutiles ; le refus de mapping des moteurs I2P les supprime. Après correction, les captures de l'hôte et des espaces réseau des applications n'ont montré aucune sortie IPv4/IPv6 inattendue dans les scénarios testés, y compris avec des trackers et pairs classiques refusés. La coupure des routeurs a fermé les sessions SAM sans repli direct observé. La reprise a nécessité d'attendre la disponibilité de SAM puis de redémarrer Hydranos ; la reconnexion automatique n'est pas validée. Ces essais ne mesurent pas les performances et ne couvrent pas l'interopérabilité avec un client complet tel qu'I2PSnark.

Références : [SAM v3](https://i2p.net/en/docs/api/samv3/) et [BitTorrent sur I2P](https://i2p.net/en/docs/applications/bittorrent/).

Un timeout de résolution après 90 secondes échoue pour la requête concernée sans fermer la session SAM ni les flux existants. Les résolutions sont sérialisées : la réponse tardive est lue complètement avant la requête suivante pour conserver le cadrage du flux. Un nom sans réponse peut donc retarder d'autres noms non mis en cache, dont les appels expirent aussi individuellement ; les destinations complètes et connexions existantes restent utilisables. Ces corrections ultérieures sont couvertes par des tests de régression et ne sont pas exercées dans les captures publiques précédentes.

Le calcul du drain classe une graduation I2P/réseau classique comme bloquée avant de compter l'espace récupérable : un déplacement impossible ne justifie donc pas la suppression d'autres torrents. `hydranos-update` refuse aussi les moteurs I2P comme sortie Internet, même sans kill switch. Les espaces au début et à la fin de `i2p_sam` sont supprimés lors de la désérialisation TOML/JSON ; une valeur composée uniquement d'espaces sélectionne le réseau classique. Un handshake SAM silencieux expire après 5 secondes ; la création d'une session avec un routeur qui répond peut toujours prendre jusqu'à 90 secondes. Les démarrages des moteurs restent séquentiels.

Les annonces et les pairs utilisent désormais deux adaptateurs SOCKS locaux authentifiés, partageant la même session SAM : 16 places de handshake sont réservées aux trackers et 112 aux pairs. Des pairs bloqués ne peuvent pas occuper les places des trackers ; les flux établis libèrent leurs places. Une erreur temporaire d'acceptation est suivie d'une nouvelle tentative avec temporisation annulable. Un pont SAM public ou invalide bloque le moteur lorsque le kill switch est actif ; sans celui-ci, le rapport le signale comme non protégé : le lien entre Hydranos et SAM n'est pas chiffré par I2P. Les adresses de boucle locale, privées et de lien local sont considérées locales ; ce réseau doit rester de confiance.

Le speedtest iperf3 est refusé pour un moteur I2P avant tout lancement de processus. Une graduation interrompue dont les moteurs ne partagent plus le même réseau est annulée avec restauration des fichiers, du torrent et de sa ligne de catalogue dans le moteur source. Le cas d'une adoption par la cible déjà réalisée est également restauré, après arrêt du torrent cible avant déplacement des fichiers.

## Garde des frontières réseau

Les moteurs classiques conservent les fichiers `.torrent` exactement comme reçus. Les trackers inutilisables sont ignorés à l'annonce, sans refuser tout l'ajout. Les annonces et scrapes directs refusent `.i2p` avant DNS ; un proxy classique existant peut continuer à résoudre ces noms. Un même hash ne peut pas être ajouté à un moteur de l'autre réseau, ni pendant la résolution d'un magnet classique. Une sélection explicite de moteur inexistant échoue sans repli seulement si un moteur I2P existe ; les installations classiques conservent le repli historique sur Race/Hoard. Les ajouts restent enregistrés en attente quand le kill switch ou Gluetun bloque un moteur classique. La répartition sans cibles reste sur les moteurs classiques ; une liste explicite ne peut pas mélanger les deux réseaux.

Chaque moteur enregistre sa famille réseau dans `<config_dir>/<engine>/swarm-network`, par fichier temporaire puis renommage et avec suppression des espaces à la lecture. Un marqueur vide est initialisé ; un échec d'écriture bloque I2P mais laisse démarrer un moteur classique. Retirer `i2p_sam` ou modifier la famille réseau laisse le moteur hors ligne. Un marqueur illisible bloque I2P mais laisse démarrer un moteur classique. Une erreur sur une autre clé d'override ne supprime plus la configuration SAM. Pour changer volontairement de réseau : arrêter le démon, vider le catalogue de ce moteur, sauvegarder sa configuration et son état, puis supprimer explicitement son marqueur. Ne pas supprimer ce marqueur tant que le moteur conserve des torrents.

Les 16 places d'admission des trackers et les 112 places des pairs sont séparées. La saturation fait attendre sur une file bornée par le listener au lieu de refuser immédiatement la connexion et de compter un faux échec distant. Les scrapes I2P disposent de 210 secondes. Les destinations Base64 et b32 produisent le même identifiant de pair et chaque destination est soumise à la limite par source sur `PeerTransport::I2p`. Les sources TCP/uTP dans les plages IPv6 ULA Docker conservent leur exemption de source partagée. Une session SAM perdue dégrade l'état de santé et le moteur est déclaré hors ligne.

Ces corrections sont vérifiées par des régressions locales. Les captures des transferts publics antérieurs ne couvrent pas les nouvelles modifications ; aucun nouveau test public ni déploiement n'est revendiqué ici.

Quand I2P existe, les ajouts concurrents sont protégés par un verrou par hash résistant aux paniques : un disque bloqué ne retient pas les autres hashes. Les lignes de catalogue appartenant à un moteur supprimé ne sont pas interprétées comme un autre réseau. Aucun verrou de frontière réseau n'est pris sur une installation exclusivement classique. `i2p://unavailable` est refusé explicitement avant tout client HTTP.

L'ajout, le changement ou le retrait de `i2p_sam` demande un redémarrage. Avant celui-ci, le chiffrement à chaud dépend du réseau du moteur en cours : le moteur classique conserve sa politique MSE, le moteur I2P garde MSE désactivé. Les handshakes BEP 10 I2P entrants et sortants annoncent le port virtuel 6881. Les annonces `stopped` en arrière-plan disposent de 240 secondes par tracker I2P, au lieu du budget global de 20 secondes des moteurs classiques.
