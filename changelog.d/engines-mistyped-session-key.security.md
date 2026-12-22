- One value of the wrong type in an engine's own `[engine.session]` block no
  longer makes the whole block ignored, its `bind_interface` included. Only that
  key is left out, and the log names it. When it is a key that decides how the
  engine leaves (interface, proxy, tunnel, `enable_ipv6`, `allow_direct`), the
  engine is kept off the network until the file is corrected. `POST
  /api/settings` refuses such a value.
