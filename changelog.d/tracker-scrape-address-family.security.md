- A tracker scrape, over HTTP or UDP, leaves from the same address family as the
  announces: IPv4 only when the engine has `enable_ipv6 = false`, and whatever
  `announce_ip_modes` says for that tracker.
