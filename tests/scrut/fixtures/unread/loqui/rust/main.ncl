let gens = import gens in
{
  cargo =
    gens.defaults { lints.clippy = { todo = "deny", dbg_macro = "warn" } }
    & { outputs."Cargo.toml" = { lints = cargo.lints } },
  license = {
    spdx | String,
    private | Bool | default = false,
    outputs."license.json" = { spdx = license.spdx },
  },
  hk =
    gens.defaults { layers.rust.fast.fmt.check = "cargo fmt --check" }
    & { outputs."hk.json" = { steps = gens.freeze (std.record.values hk.layers) } },
  github-actions =
    gens.defaults { setup.mise.uses = "jdx/mise-action", workflow.jobs.gate.timeout-minutes = 15 }
    & {
      outputs."ci.json" = {
        jobs = github-actions.workflow.jobs,
        setup = gens.freeze (std.record.fields github-actions.setup),
      },
    },
  mise =
    gens.defaults { tasks.test.run = "cargo test" }
    & { outputs."mise.json" = if std.record.has_field "tasks" mise then { tasks = mise.tasks } else {} },
}
