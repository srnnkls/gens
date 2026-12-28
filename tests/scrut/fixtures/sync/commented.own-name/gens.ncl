let gens = import gens in
let data = import "steps.yml" in
{
  ci.outputs.".github/workflows/ci.yml" = {
    name = "release",
    jobs.gate.steps = gens.freeze data.steps,
  },
}
