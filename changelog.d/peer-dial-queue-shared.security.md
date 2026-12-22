- The peers of one torrent can no longer fill its engine's dial queue. Once the
  queue is half full, a torrent adds at most 200 tracker peers a minute, and the
  last quarter is kept from DHT, LSD and PEX peers. The surplus is dropped and
  comes back with the next announce; a queue with room takes every peer as
  before.
