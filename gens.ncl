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
  license = {
    holder = "Sören Nikolaus",
    id = "MitOrApache2",
    year = "2026",
  },
  rust = {
    package = {
      repository = "https://github.com/srnnkls/gens",
    },
  },
}
& {
  rust.deny = {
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
