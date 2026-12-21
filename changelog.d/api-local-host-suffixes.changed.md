- The API also answers, with nothing to configure, under names ending in `.home`,
  `.localdomain` and `.ts.net` (Tailscale), as it already did for `.local`, `.lan`,
  `.home.arpa` and `.internal`. Any other domain name, a router's `*.fritz.box`
  included, still goes in `[daemon] allowed_hosts`.
