- A workflow that deletes torrents whose files are missing keeps them when the
  disk the files were on is not mounted, was never recorded, or is part of a
  FUSE pool (mergerfs): the files must be proven deleted.
  The link scan records the disk of the files it finds when nothing else has.
- `data_missing` of a torrent the link scan has not measured yet is unknown, as
  documented, and no longer reads as `false`.
