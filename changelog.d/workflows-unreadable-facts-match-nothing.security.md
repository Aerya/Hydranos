- A workflow no longer acts on a torrent whose tags, category or pause state
  could not be read from the database: the torrent is left out, or the whole
  pass is refused and says so in the activity. The check made just before a
  delete refuses it too when it cannot read the torrent.
