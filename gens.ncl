let loqui = import loqui in
{
  gens = "0.5.1",
  registries = {
    loqui = {
      git = "github:srnnkls/loqui",
      version = "0.6",
    },
  },
}
& loqui.common
& {
  license.terms = 'MitOrApache2 { holder = "Sören Nikolaus", year = "2026" },
  hk.hooks.check.steps.scrut = {
    glob = ["src/**/*.rs", "core/**", "crates/**", "registry/**", "tests/scrut/**", "Cargo.lock"],
    check = "mise run test:scrut",
  },
}
& loqui.ci
& {
  github-actions.workflow.jobs.gate.strategy.matrix.os = ["ubuntu-latest", "mini"],
  arbitre.self-hosted-runner.labels = ["mini"],
}
& loqui.rust
& {
  cargo = {
    package = {
      repository = "https://github.com/srnnkls/gens",
      publish = false,
    },
    crates = {
      gens.dependencies = { gens-editor = {}, gens-files = {}, gens-formats = {}, gens-git = {}, gens-nickel = {}, gens-outputs = {}, gens-project = {}, gens-registries = {} },
      gens-editor = { core = true, dependencies = { gens-outputs = {}, gens-project = {}, gens-registries = {} } },
      gens-files.dependencies = { gens-project = {}, gens-registries = {} },
      gens-formats.dependencies = { gens-editor = {}, gens-outputs = {} },
      gens-git.dependencies.gens-registries = {},
      gens-nickel.dependencies = { gens-editor = {}, gens-outputs = {}, gens-project = {}, gens-registries = {} },
      gens-outputs = { core = true, dependencies.gens-registries = {} },
      gens-project = { core = true, dependencies = { gens-outputs = {}, gens-registries = {} } },
      gens-registries.core = true,
    },
  },
  cargo-deny = {
    licenses.allow =
      loqui.rust.cargo-deny.licenses.allow
      @ ["BSD-3-Clause", "CDLA-Permissive-2.0", "ISC", "MPL-2.0", "Zlib"],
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
    fixtures = m%"$TESTDIR/fixtures/$(basename "$TESTFILE" .md)"%,
  },
  scrut.fixtures = {
    directories = m%"mkdir -p "$project""%,
    load = m%"load() { mkdir -p "${1%%.*}" && cp -R "$fixtures/$1/." "${1%%.*}"; }; export -f load"%,
  },
}
