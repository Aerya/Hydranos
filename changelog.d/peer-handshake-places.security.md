- Incoming uTP and TCP connections in their handshake are counted apart, each
  with its own places. A private address, which several peers may share behind a
  port mapping or a relay, may hold up to half of them instead of 32.
