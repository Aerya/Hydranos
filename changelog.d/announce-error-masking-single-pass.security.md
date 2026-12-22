- Masking the secrets of a tracker address in an announce error is done in one
  pass over the message, whose size no longer depends on how many parameters
  the address has. A tracker address over 8 KiB in a torrent is ignored.
