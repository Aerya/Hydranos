- A tracker list that cannot be fetched is not asked for again for 10 minutes when there is a copy
  to use, for a minute otherwise, and a webhook receiver that failed three tries is left alone for
  a minute: a workflow pass no longer waits for the same dead host once per torrent. A torrent
  added or finished meanwhile waits up to 10 minutes for the receiver or the list; a scheduled
  workflow reports the action as failed and tries again at its next pass.
