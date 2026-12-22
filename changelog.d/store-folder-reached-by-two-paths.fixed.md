- Two torrents saved in one folder by two different paths (a symbolic link, a
  second mount, another case on a volume that ignores it) are now known to
  read the same files: removing one with its files keeps those the other reads,
  and an add or a move takes the other into account.
