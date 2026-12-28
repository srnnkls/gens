let gens = import gens in { ci = { ci = { min_version | default = gens.min_version, needs | default = gens.needs, outputs = { "ci.toml" = { gens = ci.min_version, needs = ci.needs } } } } }
