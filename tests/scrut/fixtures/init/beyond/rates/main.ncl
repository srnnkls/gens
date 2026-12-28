let gens = import gens in
{ rates = { values | gens.Init | default = { least = 1, each = [2, -1e400] }, outputs."rates.json" = rates.values } }
