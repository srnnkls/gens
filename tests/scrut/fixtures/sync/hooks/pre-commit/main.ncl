let gens = import gens in
{
  pre-commit =
    gens.defaults { repos = import "hooks.toml" }
    & {
      repos
        | { _ | { hooks | gens.Keyed "id" | optional, .. } }
        | gens.Keyed "repo"
        | optional,
      outputs.".pre-commit-config.yaml" = { repos = pre-commit.repos },
    },
}
