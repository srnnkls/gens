let loqui = import loqui in
{
  registries = {
    loqui = {
      git = "github:srnnkls/loqui",
    },
  },
}
& loqui.common
& loqui.rust
& {
  license.terms = 'MitOrApache2 {
    holder = "Sören Nikolaus",
    year = "2026",
  },
  cargo = {
    package = {
      repository = "https://github.com/srnnkls/gens",
    },
  },
  hk.layers.gens.heavy.scrut = {
    glob = ["src/**/*.rs", "core/**", "registry/**", "tests/scrut/**", "Cargo.lock"],
    check = "mise run test:scrut",
  },
}
& {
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
