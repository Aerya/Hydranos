- A DHT `find_node` search now sends at most 1000 requests, reads at most 32
  nodes from one reply, and at most four routing table buckets are refreshed at
  once. The torrents' own lookups keep their share of the traffic.
