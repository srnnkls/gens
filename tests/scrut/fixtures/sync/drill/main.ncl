let screws = import screws in { drill = { drill = { size | default = screws.screws.screws.size, outputs."drill.toml" = { size = drill.size } } } }
