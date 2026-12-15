let loqui = import loqui in
{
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
    # phora's git mirrors and gens' store of registries stay inside the test directory.
    XDG_CACHE_HOME = "$PWD/.cache",
    # The registration for the Nickel language server lands in the test's own data directory.
    HOME = "$PWD/home",
    XDG_DATA_HOME = "$PWD/.local/share",
    GIT_CONFIG_GLOBAL = "/dev/null",
    GIT_CONFIG_NOSYSTEM = "1",
    GIT_AUTHOR_NAME = "gens",
    GIT_AUTHOR_EMAIL = "gens@example.com",
    GIT_COMMITTER_NAME = "gens",
    GIT_COMMITTER_EMAIL = "gens@example.com",
    # gens's core library, fetched from a local repository holding it at the running gens's tag.
    GENS_CORE_GIT = "$PWD/gens-git",
  },
  scrut.fixtures = {
    directories = m%"mkdir -p "$project" "$HOME" "$XDG_DATA_HOME""%,
    core = m%"[ -d "$GENS_CORE_GIT/.git" ] || { mkdir -p "$GENS_CORE_GIT" && cp -R "$TESTDIR/../../core" "$GENS_CORE_GIT/core" && git -C "$GENS_CORE_GIT" init -q -b main && git -C "$GENS_CORE_GIT" add core && git -C "$GENS_CORE_GIT" commit -qm core && git -C "$GENS_CORE_GIT" tag "v$version"; }"%,
  },
}
