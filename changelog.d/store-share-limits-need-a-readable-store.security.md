- The share limits and the download queue do nothing on a pass where the
  database cannot be read in full. A torrent's exemption from the limits, or a
  stop made by hand, was read as absent when the read failed. A torrent
  whose own limits cannot be read is exempt; the others keep theirs.
