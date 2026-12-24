let loqui = import loqui in
{
  gens = "0.4.2",
  registries = {
    loqui = {
      git = "github:srnnkls/loqui",
    },
  },
}
& loqui.common
& {
  license.terms = 'MitOrApache2 { holder = "Sören Nikolaus", year = "2026" },
  hk.layers.gens.heavy.scrut = {
    glob = ["src/**/*.rs", "core/**", "crates/**", "registry/**", "tests/scrut/**", "Cargo.lock"],
    check = "mise run test:scrut",
  },
  hk.layers.gens-registries.heavy.core-target = {
    glob = ["crates/gens-registries/**", "Cargo.toml", "Cargo.lock"],
    check = "rustup target add wasm32v1-none && cargo build -p gens-registries --target wasm32v1-none",
  },
}
& loqui.ci
& {
  github-actions.workflow.jobs.gate.strategy.matrix.os = ["ubuntu-latest", "mini"],
  jactionlint.self-hosted-runner.labels = ["mini"],
}
& loqui.rust
& {
  cargo = {
    package = {
      repository = "https://github.com/srnnkls/gens",
      publish = false,
    },
    crates = {
      gens.dependencies = { gens-editor = {}, gens-files = {}, gens-git = {}, gens-nickel = {}, gens-outputs = {}, gens-project = {}, gens-registries = {} },
      gens-editor.dependencies = { gens-outputs = {}, gens-project = {} },
      gens-files.dependencies.gens-project = {},
      gens-git.dependencies.gens-registries = {},
      gens-nickel.dependencies = { gens-editor = {}, gens-outputs = {}, gens-project = {}, gens-registries = {} },
      gens-outputs.dependencies.gens-registries = {},
      gens-project.dependencies = { gens-outputs = {}, gens-registries = {} },
      gens-registries = {},
    },
  },
  cargo-deny = {
    licenses.allow = [
      "Apache-2.0",
      "Apache-2.0 WITH LLVM-exception",
      "BSD-3-Clause",
      "CDLA-Permissive-2.0",
      "ISC",
      "MIT",
      "MPL-2.0",
      "Unicode-3.0",
      "Zlib",
    ],
    sources.allow-org.github = ["srnnkls"],
  },
  clippy = {
    disallowed-methods =
      loqui.rust.clippy.disallowed-methods
      @ [
        "dirs::cache_dir",
        "dirs::data_dir",
        "glob::glob",
        "glob::glob_with",
        "meros::apply",
        "meros::read",
        "phora::paths::cache_root",
      ],
    disallowed-types =
      loqui.rust.clippy.disallowed-types
      @ [
        "ignore::DirEntry",
        "ignore::Walk",
        "ignore::WalkBuilder",
        "inquire::Confirm",
        "inquire::Select",
        "inquire::Text",
        "lsp_server::Connection",
        "phora::source::GitBackend",
      ],
  },
}
& loqui.git
& loqui.cli
& {
  scrut.environment = {
    registry = m%"$(cd "$TESTDIR/../../registry" && pwd -P)"%,
    version = m%"$(sed -n 's/^version = "\(.*\)"$/\1/p' "$TESTDIR/../../Cargo.toml" | head -n 1)"%,
    project = "$PWD/project",
  },
  scrut.fixtures = {
    directories = m%"mkdir -p "$project""%,
  },
}
