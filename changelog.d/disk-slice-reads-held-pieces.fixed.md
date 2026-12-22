- A peer's request for a small piece of an incomplete torrent could put the
  whole torrent in error, when the 128 KiB read around it reached a file not
  created yet. Only held pieces are read around a request now, and only the
  bytes a request asks for can put a torrent in error.
