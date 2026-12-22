- A WireGuard `Address` wider than /16 (/48 in IPv6) is added without the route to its network, so
  it no longer changes the host's main routing table. Ordinary addresses are added as before.
