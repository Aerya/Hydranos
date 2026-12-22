- A tracker answer without `complete` and `incomplete` leaves the swarm counts
  of the torrent unknown. It read as 0 seeds and 0 leechers, which a workflow
  could match. The same goes for a scrape answer.
