let gens = import gens in
let data = import "steps.yml" in
{
  ci.outputs.".github/workflows/ci.yml" = {
    name = "release",
    jobs.gate.steps = gens.freeze data.steps,
  },
}
& { lints.outputs."lints.toml" = (import "rust-lints.toml") }
& {
  json.outputs."strict.json" = { name = data.name },
  jsonc.outputs."loose.jsonc" = { name = data.name },
}
