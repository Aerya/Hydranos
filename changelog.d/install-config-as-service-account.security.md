- `packaging/install.sh` now creates `/etc/hydranos/default.toml` and sets its
  mode as the `hydranos` account, which owns that folder, instead of as root.
  A config that is not that account's own file is left as it is, with a
  message.
