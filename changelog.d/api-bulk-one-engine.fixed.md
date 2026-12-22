- A bulk start or stop sent to one engine no longer changes the saved state of
  the copies other engines hold, and its `failed` count is right for a torrent
  held twice. When the store refuses the write the answer is a 500 and nothing
  is started or stopped.
