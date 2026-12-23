- On a private torrent, peers are now sent the extension handshake, as
  qBittorrent and Transmission send theirs: the client's name and port, and how
  many requests it takes; an incomplete torrent set to seed only says so too.
  It offers no peer exchange, hole punching or metadata, so peers still come
  from the tracker only. Between two Hydranos 50 ms apart, a private torrent
  downloads at about 125 MB/s instead of 10.
