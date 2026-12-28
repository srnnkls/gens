let gens = import gens in { ci.outputs."ci.yml".steps = gens.freeze (import "data.yml").steps }
