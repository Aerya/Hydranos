- Saving another setting of the Network tab no longer replaces, in the config
  file, an engine's network key that could not be read. The file keeps what its
  owner wrote, the engine stays off the network until the key is corrected, and
  the tab names the engine and the key. Picking an interface for the engine
  still corrects its `bind_interface`.
