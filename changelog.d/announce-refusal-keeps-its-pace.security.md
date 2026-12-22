- A tracker that refuses a torrent, or answers with an HTTP error, is asked again
  after half an hour (five minutes for a race still downloading), or its own
  interval if shorter, even when another tracker of the torrent states a shorter
  one. It was asked at every pass, up to once a minute. A forced re-announce, the
  retries of an unregistered race and `retry in` are unchanged.
