# Identité du client par moteur

Dans `/#config`, la carte **Identité du client par moteur** propose Hydranos ou
qBittorrent, avec une version stable `X.Y.Z` (un chiffre par composante).
Chaque moteur local, y compris les moteurs supplémentaires, dispose de son réglage.
L’identité active et la nécessité d’un redémarrage sont affichées séparément.
Enregistrer conserve les connexions actuelles ; **Redémarrer** arrête proprement
le daemon puis reprend les torrents avec leurs nouvelles identités.

```toml
[client_identities]
race = "native"
hoard = "qBittorrent/5.3.1"
vpn2 = "qBittorrent/4.6.7"
```

Le peer ID, le User-Agent des annonces HTTP et la version BEP 10 sont cohérents
pour chaque moteur. Cela couvre les connexions entrantes et sortantes, les
annonces UDP, les webseeds et la résolution de magnets. L’interface et la version
du programme continuent d’identifier Hydranos. Les moteurs distants se règlent
sur leur propre instance.

L’ancienne variable `HYDRANOS_CLIENT_IDENTITY` reste un défaut de compatibilité
pour les moteurs sans entrée dans cette table. Une entrée explicite, y compris
`native`, est prioritaire. Pour utiliser uniquement les réglages de l’interface,
retirez cette variable après avoir enregistré les identités souhaitées.

Changer l’identité ne change pas l’implémentation BitTorrent et ne garantit pas
l’acceptation par un tracker. Respectez les règles de vos trackers.

Ce fork publie son image Docker dans `ghcr.io/aerya/hydranos`. Les mises à jour
Docker se font avec le gestionnaire de conteneurs, en conservant `/config` et
les volumes de données. Le dépôt d’origine reste
[Kheopsian/Hydranos](https://github.com/Kheopsian/Hydranos).
