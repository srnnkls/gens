let gens = import gens in
let data = import "steps.yml" in
{
  ci.outputs.".github/workflows/ci.yml" = {
    name = data.name,
    jobs.gate.steps = gens.freeze data.steps,
  },
}
