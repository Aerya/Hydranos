- A piece is checked against its hash before it is sent, when nothing says it
  is good: the torrent was added without a check, or the file's size or date
  changed since. Each piece is read once, the result is kept across restarts.
  A piece that does not match is not sent: the torrent goes in error, with the
  piece's number, until a recheck. `[daemon] verify_on_upload = false` turns it
  off. After the update, pieces already on disk are checked as peers ask for
  them; a full recheck does it in one go.
