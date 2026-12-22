- A peer connection now ends once the peer has taken no byte of what is written
  to it for 2 minutes, so removing or pausing a torrent always closes its
  connections. Only time without progress counts: a slow peer that keeps
  reading is not affected.
