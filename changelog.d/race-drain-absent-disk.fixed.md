- The race drain no longer removes a torrent whose files cannot be reached (its
  disk is not mounted). It stays, is counted as stuck, and the log names its
  category. Files deleted from a disk that is mounted are treated as before
  when Hydranos had recorded the disk they were on.
