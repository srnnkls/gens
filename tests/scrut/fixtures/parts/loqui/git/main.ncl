let gens = import gens in
{
  hk =
    gens.defaults { hooks.pre-commit.steps.fmt.check = "mise fmt --check" }
    & { outputs."hk.json" = { hooks = hk.hooks } },
  gh-settings =
    gens.defaults { squash = true }
    & { outputs."settings.json" = { squash = gh-settings.squash } },
}
