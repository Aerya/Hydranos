- A category field that was `null` or of the wrong type (`save_path`,
  `graduate_to`, `transit`, `min_free_bytes`...), or a category made without a
  `save_path`, reset the whole category and answered success. A wrong type is
  now a 400, `null` clears an optional field alone, and editing one category no
  longer resets another whose stored entry lacks a field.
