let loqui = import loqui in
{
  name = "app",
  gens = "0.1",
  registries.loqui.path = "../loqui",
  layouts."Cargo.toml".lints = 'package,
}
& loqui.rust
& {
  license.spdx = "MIT",
  cargo.lints.clippy.print_stdout = "deny",
  hk.layers.app.fast.check.check = check,
  github-actions.workflow.jobs.bench.timeout-minutes = 30,
  github-actions.setup.nix.uses = "install-nix",
  mise.tasks.bench.run = "cargo bench",
  check = "make check",
  notes | not_exported = "for another tool",
  own = { width | default = 80, outputs."own.json" = { width = own.width } },
}
