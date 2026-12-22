- The qBittorrent import no longer repeats the answer of a server that refuses
  the login, only its status. It refuses an address with a `?` or a `#`, and
  does not follow a redirect to another host.
