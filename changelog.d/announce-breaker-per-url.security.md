- An HTTP error, or a page that is not an announce, now counts against the
  tracker URL that was asked, not against its whole host and port: the other
  torrents of that tracker keep announcing. A tracker whose own URL keeps
  failing, or that does not answer at all, is still set aside.
