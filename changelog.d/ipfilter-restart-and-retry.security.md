- The IP filter keeps the last copy of each downloaded list in
  `<data_dir>/ipfilter-cache` and applies it at startup, before the download. A
  source that fails to load is tried again after a minute, then at growing
  intervals up to an hour, instead of after `refresh_hours`.
