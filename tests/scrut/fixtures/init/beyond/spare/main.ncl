let gens = import gens in
{ spare = { value | Number | optional | gens.Init | default = 1e400, name | default = "spare", outputs."spare.json" = { name = spare.name } } }
