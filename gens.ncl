let loqui = import loqui in
{
  gens = "0.3.2",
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
    glob = ["src/**/*.rs", "core/**", "registry/**", "tests/scrut/**", "Cargo.lock"],
    check = "mise run test:scrut",
  },
}
& loqui.ci
& {
  github-actions.workflow.jobs.gate.strategy.matrix.os = ["ubuntu-latest", "mini"],
  jactionlint.self-hosted-runner.labels = ["mini"],
}
& loqui.rust
& {
  cargo.package.repository = "https://github.com/srnnkls/gens",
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
