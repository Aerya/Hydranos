# Anonymized I2P validation evidence

Evidence for Kheopsian/Hydranos#197, recorded on December 10, 2026 using i2pd 3.0.0 (0.9.71) and Java I2P 2.14.1-2. Four synthetic transfers over public I2P completed in both directions with matching SHA-256 checksums. Routers used direct Internet egress without an additional VPN.

The ZIP contains a French report, machine-readable results and six sanitized packet captures. These derivatives retain IPv4 network/transport headers only: no application payload, original private addresses or link-layer identifiers. Addresses are remapped to documentation ranges; loopback is retained. Original wire lengths are kept, so packets are intentionally truncated and transport checksums may no longer validate. IPv6 and control traffic are omitted; these derivatives cannot independently establish the IPv6 audit reported from private raw captures.

The captures exercise the NAT-PMP/UPnP correction, public transfers, invalid conventional endpoints and router failure/recovery. They predate the later network-check and lookup-timeout fixes, which have separate regression tests. Observations are bounded to the scenarios run, with no throughput claim or I2PSnark interoperability claim. Recovery required SAM availability followed by an application restart.

Raw captures contain test secrets and are intentionally excluded. This evidence branch is separate from application source and is not intended for merge.
