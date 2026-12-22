- Removing a torrent with its files no longer deletes a file that holds data
  when the .torrent lists it with a length of zero. The engine never writes
  such a file, so it was not the torrent's; an empty one still goes.
