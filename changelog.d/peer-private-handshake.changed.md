- On a private torrent, peers are now sent the extension handshake, as
  qBittorrent and Transmission send theirs: the client's name and port, and how
  many requests it takes. It offers no peer exchange, hole punching or metadata,
  so peers still come from the tracker only. Between two Hydranos 50 ms apart, a
  private torrent with 4 MiB pieces downloads at about 175 MB/s instead of 10.
