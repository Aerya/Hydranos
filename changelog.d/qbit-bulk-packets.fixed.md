- The qBittorrent routes that change every torrent (`addTags`, `removeTags`, `deleteTags`,
  `setCategory`, pause, resume, `setForceStart` with `hashes=all`) write 10,000 torrents at a
  time and let other requests through in between; each packet is applied whole or not at all.
  Deleting many tags reads the catalogue once instead of once per tag.
