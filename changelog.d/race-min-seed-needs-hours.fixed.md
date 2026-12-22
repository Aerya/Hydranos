- `POST /api/announce/min-seed` refuses a body with neither `hours` nor `clear`.
  It was saved as 0 hours, which lets the torrents of that tracker be removed.
