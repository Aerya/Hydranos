- With an upload or download limit set, a connection could go quiet with
  requests still waiting, until the other side sent something. The waiting
  blocks now go out when their turn comes.
