- The race drain skips a volume whose own policy or quota cannot be read, and
  says so in the log, instead of following the global default. It also skips
  the pass when it cannot read which graduations are under way. Editing one
  mark of a volume whose saved policy cannot be read is refused: send all three.
