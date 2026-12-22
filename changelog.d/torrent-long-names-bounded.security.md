- Reading a torrent or a magnet's metadata no longer copies a folder's name
  without bound for every file below it. A name longer than any filesystem
  holds (over 1023 bytes), or a file list whose paths pass 128 MiB in all, is
  refused when the torrent is added. A torrent already held keeps loading.
