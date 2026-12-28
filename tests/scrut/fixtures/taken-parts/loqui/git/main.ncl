{ hk = import "hk.ncl", merges = { squash | default = true, outputs."merges.json" = { squash = merges.squash } } }
& { limits = { depth | default = 3 } }
