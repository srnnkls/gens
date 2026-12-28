let loqui = import loqui in
let steps = loqui.git.hk.hooks.pre-commit.steps in
{ registries.loqui.path = "../loqui" }
& loqui.python
& {
  ruff.line-length = 88,
  own = { check = steps.fmt.check, outputs."own.json" = { check = own.check } },
  gh-settings = loqui.git.gh-settings,
}
