- The race drain counts the graduations still queued or being copied as space
  on its way out: it no longer picks, or deletes, more torrents at each check
  until the first copy ends. A torrent with a file missing from the disk is
  reported instead of being queued again at each check.
