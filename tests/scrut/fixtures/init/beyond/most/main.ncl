let gens = import gens in
{ most = { value | Number | gens.Init | default = 1e400, outputs."most.json" = { value = most.value } } }
