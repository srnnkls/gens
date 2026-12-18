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
    version_next = m%"${version%.*}.$((${version##*.} + 1))"%,
    project = "$PWD/project",
    # gens's core library, fetched from a local repository holding it at tags: v0.2.0, a core from
    # before cores named the gens they need, importing what gens writes as virtual files, also
    # tagged v1.0.0 as a fork's release; v99.0.0, one needing a gens to come; and the running
    # gens's own core, also tagged at its next patch.
    GENS_CORE_GIT = "$PWD/gens-git",
  },
  scrut.fixtures = {
    directories = m%"mkdir -p "$project""%,
    core = m%"
      core_at() {
        rm -rf "$GENS_CORE_GIT/core" && cp -R "$TESTDIR/../../core" "$GENS_CORE_GIT/core" || return
        case "$1" in
          old)
            rm "$GENS_CORE_GIT/core/gens.ncl"
            find "$GENS_CORE_GIT/core" -name '*.ncl' -exec perl -pi -e 's#import (files|glob|host)\b#import "nickelfs://gens/$1.ncl"#' {} +
            ;;
          own) ;;
          *) echo "{ gens = \"$1\" }" >"$GENS_CORE_GIT/core/gens.ncl" ;;
        esac
        git -C "$GENS_CORE_GIT" add -A core && git -C "$GENS_CORE_GIT" commit -qm core
        shift && for tag in "$@"; do git -C "$GENS_CORE_GIT" tag "$tag"; done
      }
      [ -d "$GENS_CORE_GIT/.git" ] || {
        mkdir -p "$GENS_CORE_GIT" && git -C "$GENS_CORE_GIT" init -q -b main \
          && core_at old v0.2.0 v1.0.0 && core_at 99.0 v99.0.0 && core_at own "v$version" "v$version_next"
      }
    "%,
  },
}
