- The race drain and the share limits wait for the minimum seeding time of every
  tracker a torrent lists, not only the first. A private torrent that lists one
  tracker with no `announce_min_seed_hours` is protected, as with a single
  tracker; the undeclared backup trackers of a public one change nothing.
