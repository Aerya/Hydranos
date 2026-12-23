- A tracker that gives each torrent its own announce URL is set aside again when
  its server is down (502, 503, 504, or 520 to 524): five torrents told so, on five URLs with
  no success in between, pause it for ten minutes. Each URL was counted alone, so
  every torrent kept announcing. One URL, or one torrent, that fails this way
  does not pause the tracker for the others.
