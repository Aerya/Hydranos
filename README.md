# Hydranos — fork Aerya

Basé sur [Hydranos de Kheopsian](https://github.com/Kheopsian/Hydranos). Synchronisé avec la branche amont `main` le 8 décembre 2026 (Hydranos 4.12.0, commit `a2b52e76`).

La synchronisation inclut `serde_json` 1.0.157, qui corrige RUSTSEC-2026-0649.

Les 15 derniers commits amont corrigent notamment les annonces et leur régulation par tracker, les limites de partage et les métadonnées. Le test Windows conserve l’attente de suppression complète désormais intégrée en amont.

Les nouvelles installations système utilisent un compte `hydranos` dédié ; les installations existantes conservent leur utilisateur sauf migration explicite avec `--drop-root`. Les listes de filtrage IP locales doivent être placées dans une racine de téléchargement autorisée, hors des dossiers de configuration et de données internes.

**Uniquement dans ce fork**

- **Filtre IP pendant la connexion** : une interdiction ajoutée entre la négociation du pair et le démarrage de sa boucle de session est prise en compte dès le premier tour. Les tests d’interopérabilité réinitialisent aussi le filtre en cas d’échec pour préserver les tests suivants.

- **IP de sortie par moteur** : le badge ouvre le détail des chemins réseau avec le nom du moteur, son chemin configuré (VPN WireGuard/Gluetun, proxy, directe ou interface) et ses IP mesurées IPv4/IPv6. Une IP partagée reste associée à chaque moteur. I2P indique sa session SAM sans IP publique ; une sonde sans réponse reste inconnue. Le bouton d’actualisation est séparé dans le panneau. Le mode incognito masque aussi les IP du détail et des infobulles. Le type de chemin décrit la configuration, sans prouver à lui seul l’absence de fuite. La mesure est celle de la sonde HTTP du moteur : un proxy dédié aux annonces est distingué du proxy SOCKS5 des pairs.

- **Stockage dans le bandeau**, inspiré du rendu de [Dockge-Enhanced](https://github.com/Aerya/Dockge-Enhanced) : nom, barre d'occupation, pourcentage utilisé et espace libre, avec unités lisibles. **Config → Stockage** permet de choisir les volumes affichés et leur nom (préférences de ce navigateur). Cliquer ouvre une fenêtre au-dessus de l'interface, avec capacité totale et chemins racines, sans la liste des sous-dossiers. Les volumes sont détectés depuis les torrents, catégories et `download_roots` ; pour ajouter un disque, le monter dans le conteneur puis déclarer son chemin dans `download_roots`. Les bind mounts du même système de fichiers sont regroupés. Les chiffres incluent les données hors Hydranos et excluent les quotas du drain ; l'espace réservé au système peut expliquer une différence entre capacité et somme occupé/libre.
- **Messages réseau lisibles** : délais dépassés, erreurs DNS, réseau inaccessible et connexion refusée expliqués en français, sans afficher de passkey. Un échec de tracker ne prouve pas une erreur de fichier torrent.
- **Tri des trackers** : cliquer sur Tracker, Torrents, Statut, Passkey, Seed minimum, Annonce ou Erreurs pour inverser le tri, mémorisé dans le navigateur. Les alertes affichent leur moteur : une panne VPN ne signifie plus que le tracker est hors ligne partout. Une URL contenant `passkey` ne transforme plus une panne DNS en erreur d’authentification.
- **Passerelle et bridge interne Docker** : autorisations de transfert limitées aux deux ports virtuels Hydranos/Gluetun, pour les versions Docker qui filtrent les paquets bridgés hors sous-réseau. Les protections VPN et l'isolation des autres conteneurs restent actives.

- **Passerelle vers un Gluetun existant, par moteur** : sans seconde instance VPN ni import de profil ; DNS du tunnel, isolation sans repli direct, port entrant TCP/UDP et réconciliation après recréation des conteneurs. Les autres moteurs peuvent rester en direct. [Installation et limites](packaging/gluetun-gateway/README.md) · [#188 refusée](https://github.com/Kheopsian/Hydranos/pull/188).
- **Client spoofing par moteur** : identité Hydranos ou qBittorrent, version configurable, Peer ID/User-Agent/BEP 10 cohérents ; validation, identité active et application après redémarrage. Compatible avec `HYDRANOS_CLIENT_IDENTITY`, le réglage du moteur étant prioritaire. [Détails](docs/CLIENT-IDENTITY.md) · [#186 refusée](https://github.com/Kheopsian/Hydranos/pull/186).
- **Distribution et maintenance** : image `ghcr.io/aerya/hydranos:latest` AMD64/ARM64, installation et mises à jour depuis ce fork, [synchronisation amont tous les trois jours](docs/FORK-SYNC.md).

**Contribution I2P proposée en amont**

- **Moteurs Race/Hoard dédiés I2P** : routeur externe via SAM 3.1, annonces et pairs avec la même destination, création depuis la WebUI, refus des connexions classiques et des transferts locaux entre les deux réseaux. Aucune ouverture de port Internet via UPnP/NAT-PMP, même si `auto_port_forward` est activé. Les sondes Internet du contrôle réseau ignorent ces moteurs ; un timeout de résolution ne ferme plus leur session SAM. Le drain exclut les graduations entre réseaux incompatibles, l’updater refuse une sortie via I2P et `i2p_sam` est normalisé à la lecture. Un handshake SAM silencieux expire après 5 secondes. Support expérimental : quatre transferts de données synthétiques vérifiés par SHA-256 entre Java I2P et i2pd sur le réseau public, dans les deux sens, avec des réponses de tracker compactes et non compactes. Les routeurs de test utilisaient une sortie directe, sans VPN supplémentaire. [Configuration et limites](docs/I2P.md) · [PR amont #197](https://github.com/Kheopsian/Hydranos/pull/197). Adaptateurs SOCKS distincts : 16 places réservées aux trackers et 112 aux pairs ; reprise après erreur d’acceptation. Les ponts SAM publics ou invalides bloquent le moteur avec le kill switch ; sans celui-ci, ils sont signalés comme non protégés car SAM n’est pas chiffré. Le speedtest iperf3 est refusé pour I2P. Une graduation interrompue est restaurée dans son moteur source si le réseau des moteurs a changé.

**Également intégrés au projet d’origine**

- **Statuts et statistiques trackers** : présence non confirmée en état neutre, noms réels des moteurs et courbes séparées sans écrasement des valeurs des moteurs personnalisés. [#194](https://github.com/Kheopsian/Hydranos/pull/194).

- **Glisser-déposer de torrents** : aperçu local, aucun envoi avant confirmation, placement selon la catégorie ou moteur local explicite ; dossier facultatif avec catégorie, requis sans catégorie. Même sélection de moteur pour fichiers, chemins serveur et magnets. [#190](https://github.com/Kheopsian/Hydranos/pull/190).

- **Navigation et fiches par moteur** : sous-onglets Hoard, noms lisibles, sélection/compteurs/événements isolés, détails/fichiers/trackers/erreurs du bon moteur ; aide clic droit et Ctrl+A. **Trackers** : copie de passkey, modification d’annonce individuelle ou en lot, conservation des autres URL et niveaux, progression/annulation/bilan. [#189](https://github.com/Kheopsian/Hydranos/pull/189).
- **Actualisation sans F5 après ajout externe** : API qBittorrent, PornScout, cross-seed ; listes filtrées et récupération du flux d’événements. [#187](https://github.com/Kheopsian/Hydranos/pull/187).
- **Clé API dans Config → Compte** : afficher/masquer/copier, copie compatible HTTP et attente du presse-papiers bornée. [#191](https://github.com/Kheopsian/Hydranos/pull/191) · [#192](https://github.com/Kheopsian/Hydranos/pull/192).
- **Réseau par moteur dans Config** : interface active, IP de sortie, coupe-circuit effectif, actualisation sur demande ; sélection compacte de l’interface avec validation et redémarrage, sans changer proxy/DNS/protections ; raccourci de création Race/Hoard. [#193](https://github.com/Kheopsian/Hydranos/pull/193).
- **Autres améliorations présentes dans les deux projets** : [doublons physiques et hardlinks cross-seed #182](https://github.com/Kheopsian/Hydranos/pull/182), [page d’accueil configurable #183](https://github.com/Kheopsian/Hydranos/pull/183), [contraste des fiches Daylight #184](https://github.com/Kheopsian/Hydranos/pull/184), [correction uTP IPv4/IPv6 #185](https://github.com/Kheopsian/Hydranos/pull/185).

**Comprendre la page Trackers**

| Indication | Signification |
|---|---|
| **Annonce OK** | L’annonce au tracker a réussi. |
| **Présence non confirmée** | Le tracker ne confirme pas notre adresse dans la liste des pairs renvoyée. Il peut exclure le demandeur de sa réponse : cet état neutre ne prouve pas un problème de partage. |
| **À corriger : n** | Nombre de trackers distincts refusant la passkey ou présentant une différence IPv4/IPv6 lors de la vérification d’adresse. |
| **Connexion : n** | Nombre de trackers distincts injoignables (délai dépassé, DNS ou connexion) ou limitant la fréquence des requêtes. |
| **Moteur** | Nom réel du moteur, y compris les moteurs personnalisés. Le graphique conserve une courbe d’envoi distincte pour chacun ; un moteur personnalisé n’est pas assimilé à « race ». |

Les compteurs du menu comptent des **trackers**, pas des torrents ni des occurrences d’erreurs. Les trackers masqués ou mis en sourdine sont exclus ; les compteurs nuls ne sont pas affichés. Les erreurs couvrent la dernière heure, tandis que les vérifications d’adresse utilisent leur dernier résultat. Les explications restent accessibles dans la page, y compris sur mobile. La traduction « À corriger » est réservée aux alertes : la colonne **Action** de l’activité des workflows conserve son intitulé.

Ces statuts concernent le code des branches, pas les images publiées ou déployées. La passerelle externe #188 est propre au fork ; Hydranos possède aussi ses propres fonctions VPN/Gluetun.

Pour installer cette version avec les exemples Docker ci-dessous, utilisez **`ghcr.io/aerya/hydranos:latest`** à la place de l’image `ghcr.io/kheopsian/hydranos`. Le tag `latest` du fork suit sa branche `main`.

La présentation et la documentation du projet d’origine sont conservées ci-dessous ; leurs liens et exemples peuvent désigner les versions publiées par Kheopsian.

---

# Hydranos

**Seed over a million torrents from one box.** Hydranos is a self-hosted BitTorrent client built for that scale on a single machine, with a live web UI, a native REST API and a qBittorrent-compatible API, so your `*arr` / autobrr / cross-seed setup keeps working unchanged.

In production it seeds 1.05 million torrents from one process in 6.6 GiB of memory, announcing faster than the catalogue needs ([measured, with what is late and why](docs/scale-1m.md)).

Same machine, ~290,000 torrents, four clients ([method and caveats](docs/scale-290k.md): single runs, read them as orders of magnitude; Hydranos measured on 4.2):

| | Hydranos 4.2 | Transmission 4.1.3 | qBittorrent 5.2.3 | rtorrent 0.16.24 |
|---|---|---|---|---|
| Cold start to API | 95-125 s | 48 min | 91 min | 15 h 21 min |
| RAM after load | 2.8 GiB | 12.3 GiB | 15.6-18.3 GiB | 31.3 GiB |
| Announces/s | 146-155 | 13.6 default, 61 raised | ~15 default, 86 raised | ~4-12 |

<!-- GIF: scrolling the 100k-row list -->

Configuration shows each engine’s active interface and exit IP, with an interface selector and Save button on its row. Saving affects only that engine’s interface, preserves proxy/DNS/kill-switch policy and requires a restart to change its running route. A shortcut opens the engine creation form (name and Race/Hoard role) under Nodes. Names come from the engine list, never a fixed VPN name.

The Trackers page distinguishes a successful announce from presence in the returned peer list: “presence unconfirmed” is neutral, because trackers may omit the requesting peer. Tracker statistics and chart legends show actual engine names, with a separate upload series for each engine (including custom engines).

## Quick start

```sh
docker run -d --name hydranos --restart unless-stopped --stop-timeout 150 \
  --ulimit nofile=1048576:1048576 \
  -p 8199:8199 -p 16171:16171/tcp -p 16171:16171/udp -p 16172:16172/tcp -p 16172:16172/udp \
  -v "$PWD/config:/config" -v "$PWD/data:/data" \
  ghcr.io/kheopsian/hydranos:latest
docker logs hydranos | grep 'setup code'
```

Pin a release tag (`:v4.7.0`) instead if you want to choose when you upgrade, and back up `./config` before each upgrade (see [Upgrading and rolling back](#upgrading-and-rolling-back)).

- UI and API: <http://localhost:8199>. Open it, enter the one-time **setup code** from the log and create the admin account (the first-run screen only answers callers on this machine or a private network).
- Config, resume data and the SQLite store: `./config` (mounted at `/config`, seeded on first start). Payload data: `./data`. BitTorrent ports 16171 (race) and 16172 (hoard) are published too.
- Scripts talk to the API with the key kept in `config/default.toml`, sent as `X-Api-Key` ([`docs/API.md`](docs/API.md)).
- Bare metal: unpack the Linux tarball (amd64 or arm64) from the [releases](https://github.com/Kheopsian/Hydranos/releases) and run `sudo ./install.sh` (systemd, see [`packaging/install.sh`](packaging/install.sh)). Windows: the zip from the same page, see [`packaging/README-windows.md`](packaging/README-windows.md).
- Full walkthrough: [Installation & First Run](https://github.com/Kheopsian/Hydranos/wiki/Installation-and-First-Run).

The destination folder is visible in the add form. With a category selected, leave it empty to let the server use the category path or each destination node’s own folder; an explicit path overrides that choice. Without a category, a folder is required before upload. Choosing an engine alone does not choose a folder.

## Adding torrents from the browser

Drop one or more `.torrent` files anywhere on the WebUI to open **Add Torrent** with a local preview. Keep **From category** to use the category placement (including targets, spread and remote nodes), or explicitly choose a local **Destination engine** to override it. Check the category and save path, then press **Add Torrent**. No file is uploaded on drop. When an engine is explicitly chosen, all files in the selection go to it; otherwise no engine is sent and the category controls placement. The same selector also applies to files chosen with the file picker, server paths and magnets. Remote nodes are not listed in this selector.

The Trackers tab separates **Action needed** alerts (passkey rejection or an IPv4/IPv6 discrepancy) from **Connection** warnings (reachability or rate limiting). Each badge counts distinct trackers, excluding hidden and muted hosts. The page explains the counts without requiring a hover: errors cover the last hour and address checks use the latest result. No badge appears when there are no alerts.

## What sets it apart

- **Two engines, two jobs.** **Race** is for releases you race: torrents in a race-mode category (the default) live there for a while — aggressive (it re-announces every 5 s while the tracker has not registered the upload yet), with a detailed per-torrent timeline and metrics — and are usually removed once your tracker's rules allow it; the few you want to keep can **graduate** to hoard. **Hoard** is the long-term library engine, built to stay light at a million torrents (no piece-hash tables kept for seeds, about 10 KiB per torrent); categories in hoard mode (cross-seeds, long-term imports) send torrents straight there. Each engine has its own port and its own rules ([`docs/API.md`](docs/API.md)).
- **Light at scale.** 2.8 GiB of RAM for ~293,000 torrents (about 10 KiB each) and a cold start of 95-125 s, in the table above ([`docs/scale-290k.md`](docs/scale-290k.md)).
- **Your automation keeps working.** A qBittorrent v2 API shim (`/api/v2/*`) for Sonarr/Radarr, autobrr and cross-seed, and an importer for an existing qBittorrent library ([`docs/API.md`](docs/API.md)).
- **Tracker conformance, documented and tested.** Every rule names the test that asserts it, and `tools/interop/run.sh` plays the client against opentracker, Torrust and qBittorrent/libtorrent in CI ([`docs/BITTORRENT-CONFORMANCE.md`](docs/BITTORRENT-CONFORMANCE.md)).
- **Workflows.** Rules built from conditions and actions over the library, previewed with a dry run before they run ([`docs/API.md`](docs/API.md)).

## Upgrading and rolling back

`:latest` follows each release. To upgrade only when you decide, pin a release tag (`ghcr.io/kheopsian/hydranos:v4.7.0`) and change it on purpose; with `:latest`, an image auto-updater upgrades you as soon as a release is out. Read the [`CHANGELOG.md`](CHANGELOG.md) first: a *major* number change means the upgrade needs more than replacing the binary.

**Back up before you upgrade:** stop the container (`docker stop hydranos`, or `docker compose stop`; it flushes the resume data) and copy the whole `config/` folder (bare metal: `/etc/hydranos` and `/var/lib/hydranos`; Windows: the folder holding `hydranos.exe`). It holds `default.toml` (API key, password hash), `hydra.db` and `bench.db`. There is no automatic backup yet. To go back, stop, restore that copy and start the previous tag. Only the latest release gets fixes, and only the 10 most recent releases keep their images and archives ([`SECURITY.md`](SECURITY.md)); older ones are built from the tag. No downgrade procedure is documented: treat the backup as the way back.

---

## Also in the box

- **Networking per engine**: managed WireGuard (a tunnel per engine, with
  port forwarding), gluetun, SOCKS5 or a PROXY-v2 relay, an interface pin,
  and a kill switch that keeps an engine off the network when its way out
  is down.
- **qBittorrent's day-to-day features**: the download queue (including
  "do not count slow torrents"), share limits, speed limits, RSS feeds with
  automatic download rules, file priorities, sequential download, magnets,
  UDP trackers and LSD.
- **Several machines behind one UI**: engines on other machines enrol as
  nodes, and torrents move between them.
- **Existing data**: an add hash-checks what is already on disk instead of
  downloading over it, and a qBittorrent library can be imported as is.
- **Observability**: Prometheus `/metrics`, a benchmark tab with a line
  speedtest and before/after comparison, and an MCP server for AI assistants.
- **Linux (Docker or bare metal) and Windows.**

---

## For tracker operators

What Hydranos puts on the wire is documented, rule by rule, in
**[`docs/BITTORRENT-CONFORMANCE.md`](docs/BITTORRENT-CONFORMANCE.md)**. Every
claim there names the test that asserts it: the unit suite runs offline in
seconds, and `tools/interop/run.sh` runs the client against opentracker,
Torrust in private mode and qBittorrent/libtorrent, reading the verdict from
their state rather than ours. Both run on every push. In short:

- **Session counters.** `uploaded`/`downloaded` count from `started`, never
  the lifetime total; `left` comes from the pieces held.
- **BEP 3 events per tracker.** `started`, `completed` (once, to every tracker
  that saw us leech, retried if one is down) and `stopped`; a cross-seed is
  never a snatch.
- **Your floors hold.** `min interval`, BEP 31 `retry in` and `Retry-After` are
  obeyed per tracker, races included. Only a re-announce a person forces
  crosses `min interval`, as qBittorrent's does. An unregistered race is
  retried every 5 s for 6 minutes (`registration_retry_minutes`), the
  window autobrr uses. BEP 12 tier order is
  respected, and `tracker id` is echoed back.
- **One identity.** Peer id `-HY####-`, the same to every tracker and every
  peer, `User-Agent: Hydranos/<version>`, a stable secret `key`. An explicit,
  restart-only [identity override](docs/CLIENT-IDENTITY.md) is available; native
  identity remains the default.
- **Private torrents stay private** (BEP 27): no DHT, PEX, hole punching or
  LSD, and peers named by other peers are ignored.
- **Scrape only for what is not announced yet.** Swarm counts come from the
  announce response; a torrent no tracker has answered for (queued at boot,
  stopped) is scraped (BEP 48 / BEP 15) for its counts and nothing else.

---

## Screenshots

All screenshots below are taken with **incognito mode on**: torrent names,
categories, paths, IPs and tracker hostnames are replaced by stable fakes.

**Overview** — live dashboard: global up/down, seeding/leeching counts,
per-session throughput.

![Overview](docs/img/hydra_01_overview.png)

**Race** — one finished race in detail: where it placed in the swarm, how
the download went, which peers it came from, and what it has uploaded since.

![Race](docs/img/hydra_02_race_timeline.png)

**Hoard** — the long-term seeding library, filtered by tracker, state and
category.

![Hoard](docs/img/hydra_03_hoard.png)

**Trackers** — one row per tracker actually announced to: passkey override,
announce IP family, seed obligation, and the errors seen in the last hour.

![Trackers](docs/img/hydra_06_trackers.png)

**Benchmark** — traffic per engine, disk and cache health, and whether the
announces keep up with the catalogue, from fifteen minutes to thirty days;
plus a line speedtest and a before/after comparison around a change.

![Benchmark](docs/img/hydra_05_benchmark.png)

**Workflows** — rules over the library, built from conditions and actions and
previewed before they run. Here: tag every torrent in the media categories whose
files have no hardlink outside Hydranos, i.e. that can be deleted without
losing anything.

![Workflows](docs/img/hydra_07_workflows.png)

---

## Documentation

Install steps, architecture, every networking mode and the edge cases live in
the **[Wiki](https://github.com/Kheopsian/Hydranos/wiki)**:

- [Installation & First Run](https://github.com/Kheopsian/Hydranos/wiki/Installation-and-First-Run)
- [Migrating from qBittorrent](https://github.com/Kheopsian/Hydranos/wiki/Migrating-from-qBittorrent)
- [Architecture](https://github.com/Kheopsian/Hydranos/wiki/Architecture)
- [Networking Modes](https://github.com/Kheopsian/Hydranos/wiki/Networking-Modes)
- [Deployment Topologies](https://github.com/Kheopsian/Hydranos/wiki/Deployment-Topologies)
- [Categories & Routing](https://github.com/Kheopsian/Hydranos/wiki/Categories-and-Routing)
- [Adding Torrents & Existing Data](https://github.com/Kheopsian/Hydranos/wiki/Adding-Torrents-and-Existing-Data)
- [qBittorrent Shim & Automation](https://github.com/Kheopsian/Hydranos/wiki/qBittorrent-Shim-and-Automation)
- [Queue, Share and Speed Limits](https://github.com/Kheopsian/Hydranos/wiki/Queue-Share-and-Speed-Limits)
- [RSS & Automatic Downloads](https://github.com/Kheopsian/Hydranos/wiki/RSS-and-Automatic-Downloads)
- [VPN & Egress](https://github.com/Kheopsian/Hydranos/wiki/VPN-and-Egress) · [Managed WireGuard](https://github.com/Kheopsian/Hydranos/wiki/Managed-WireGuard)
- [Prometheus Metrics](https://github.com/Kheopsian/Hydranos/wiki/Prometheus-Metrics)
- [Configuration Reference](https://github.com/Kheopsian/Hydranos/wiki/Configuration-Reference)
- [Troubleshooting](https://github.com/Kheopsian/Hydranos/wiki/Troubleshooting) · [Known Limitations](https://github.com/Kheopsian/Hydranos/wiki/Known-Limitations)

RSS feed types, Torznab URLs and where the API key goes:
[`docs/RSS-FEEDS.md`](docs/RSS-FEEDS.md). API reference: [`docs/API.md`](docs/API.md). Companion VPS relay:
[hydra-relay](https://github.com/Kheopsian/hydra-relay).

---

## License

Hydranos is licensed under the **GNU Affero General Public License v3.0** (AGPL-3.0).
See [`LICENSE`](LICENSE). In short: you're free to run, study, modify, and
share it, including self-hosting a modified version, but if you offer a modified
Hydranos to others over a network, you must make your source available under the
same license.
