- `[daemon] allowed_hosts` written as a single string (`allowed_hosts = "hydra.example.net"`)
  stopped the daemon at startup with a TOML type error. One name is now read as a
  list of one, and the 403 for an unknown host gives the exact line to write:
  `allowed_hosts = ["hydra.example.net"]`.
