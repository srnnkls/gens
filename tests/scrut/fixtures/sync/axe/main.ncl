let screws = import screws in { axe = { axe = { size | default = screws.screws.screws.size, outputs."axe.toml" = { size = axe.size } } } }
