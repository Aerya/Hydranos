- A peer we dialled over an encrypted connection could announce up to 65,535
  bytes of handshake padding and have us set that much aside and read it all.
  More than the 512 bytes the protocol allows is now refused on its length, as
  it already was on incoming connections.
