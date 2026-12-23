- Downloading from a peer that is far away is faster. At most 32 blocks were
  asked of a peer at a time, which held one 50 ms away to about 10 MB/s
  whatever its line. The number now follows what the peer delivers, up to what
  it says it accepts and 2000 blocks at most (500 when the engine has less than
  2 GB of download memory). A torrent with pieces under 1 MiB stops earlier, as
  one peer is still asked for at most 32 pieces at a time. A slow peer, or one
  that does not say, is still asked for 32 blocks.
