# Written by gens sync: what it wrote into each file, and where each value came from.
{
  ".github/workflows/ci.yml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "jobs.gate.steps" = { owned = "bd3d2c4aa13dbbe0816a0e4aff9b3cd918208ced377f88b8b8608edd991b7283" },
        name = { owned = "ef173e6ef1eadabebf697a84c0c819b54cd6176f87a2d15098eb6316e5d84b12" },
      },
      containers = [
        "jobs",
        "jobs.gate",
      ],
      comments = {
        "jobs.gate.steps" = [
          {
            within = [
              0,
            ],
            slot = "above",
            text = "check out without credentials",
          },
          {
            within = [
              0,
              "uses",
            ],
            slot = "trailing",
            text = "v4.3.0",
          },
          {
            within = [
              1,
              "run",
            ],
            slot = "trailing",
            text = "the gate",
          },
        ],
        name = [
          {
            within = [],
            slot = "above",
            text = "the workflow's name",
          },
          {
            within = [],
            slot = "trailing",
            text = "shown in the checks",
          },
        ],
      },
    },
    origins = {
      "jobs.gate.steps" = "ci/ci.outputs.\".github/workflows/ci.yml\".jobs.gate.steps",
      name = "ci/data.name",
    },
    sources = {
      "jobs.gate.steps" = 'unregistered,
      name = 'unregistered,
    },
    containers = {
      jobs = 'Members,
      "jobs.gate" = 'Members,
    },
    created = true,
  },
  "Cargo.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "bin[name=\"serve\"]" = { owned = "7864cb44bd67fdc216c06f3bd0135ddd6bc86184189d51f6d7d0f57c3233fe65" },
        "bin[name=\"work\"]" = { owned = "13a0319c2ddee2bfaeadebc46f5d6ad8cd24f238959983a53b121f1069cf2f65" },
        "features.default[=\"tls\"]" = { owned = "dac179c6509b8108ff7c5b897ec03e78fa16d6b7ba5b741e1eeb01bf3c89f4d6" },
      },
      containers = [
        "bin",
        "features",
      ],
    },
    origins = {
      "bin[name=\"serve\"]" = "own/own.outputs.\"Cargo.toml\".bin.serve",
      "bin[name=\"work\"]" = "own/own.outputs.\"Cargo.toml\".bin.work",
      "features.default[=\"tls\"]" = "own/own.outputs.\"Cargo.toml\".features.\"default\"",
    },
    sources = {
      "bin[name=\"serve\"]" = 'unregistered,
      "bin[name=\"work\"]" = 'unregistered,
      "features.default[=\"tls\"]" = 'unregistered,
    },
    containers = {
      bin = { Keyed = "name" },
      features = 'Members,
      "features.default" = 'Set,
    },
    created = true,
  },
  LICENSE = {
    text = {
      hash = "0332c8bb159126c1c2a4865ee818bd4d2f2383933e7578fa1245260c593eb6a3",
      seeded = true,
      origin = "license/license.outputs.LICENSE",
      source = 'unregistered,
    },
  },
  "adopted/NOTES.md" = {
    registries = {
      rustfmt = {
        registry = "styled",
      },
    },
    text = {
      hash = "fcbc800db3f1867000b852f1ce0044b8f1584f76ade1ed6e65189824f95c3cda",
      adopted = true,
      origin = "rustfmt/rustfmt.notes",
      source = 'project,
    },
  },
  "adopted/deny.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "bans.deny[crate=\"openssl\"]" = { owned = "9c4719697ee7456a5610142dd7e78d7892ea54e7a847ea32c2ba54cdd7cf59d4" },
        "bans.deny[crate=\"redb\"]" = { owned = "b059e62484e0bbb07059d36a391b3b0be0b858d6f2472d8dcd7313adbf671bd0" },
      },
    },
    origins = {
      "bans.deny[crate=\"openssl\"]" = "cargo-deny/cargo-deny.bans.deny.openssl",
      "bans.deny[crate=\"redb\"]" = "cargo-deny/cargo-deny.bans.deny.redb",
    },
    registries = {
      cargo-deny = {
        registry = "keyed",
      },
    },
    sources = {
      "bans.deny[crate=\"openssl\"]" = 'project,
      "bans.deny[crate=\"redb\"]" = 'project,
    },
    containers = {
      bans = 'Members,
      "bans.deny" = { Keyed = "crate" },
    },
    adopted = [
      "bans.deny[crate=\"openssl\"]",
    ],
  },
  "adopted/lint.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "select[=\"E\"]" = { owned = "43e6e2bebb3774311cf0c867d2fae5da733792224e8bac1d455eff172ff6af27" },
        "select[=\"F\"]" = { owned = "66804d12743756eb85fb3115e558e09a95661b3d0f176ac5318ac90dd6fe7811" },
      },
    },
    origins = {
      "select[=\"E\"]" = "lint/lint.select",
      "select[=\"F\"]" = "lint/lint.select",
    },
    registries = {
      lint = {
        registry = "registry",
      },
    },
    containers = {
      select = 'Set,
    },
    adopted = [
      "select[=\"E\"]",
    ],
    created = true,
  },
  "adopted/rustfmt.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        hard_tabs = { owned = "b5bea41b6c623f7c09f1bf24dcae58ebab3c0cdd90ad966bc43a45b44867e12b" },
        max_width = { owned = "ad57366865126e55649ecb23ae1d48887544976efea46a48eb5d85a6eeb4d306" },
      },
    },
    origins = {
      hard_tabs = "rustfmt/rustfmt.tabs",
      max_width = "rustfmt/rustfmt.width",
    },
    registries = {
      rustfmt = {
        registry = "styled",
      },
    },
    sources = {
      hard_tabs = 'project,
      max_width = 'project,
    },
    adopted = [
      "hard_tabs",
      "max_width",
    ],
  },
  "keyed/deny.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "bans.deny[crate=\"redb\"]" = { owned = "89af99b35580c0adaea90985ce5d30587e15ea49cc9e671e404908a812bb9969" },
        "bans.deny[crate=\"regex\"]" = { owned = "93cf79b9843a588381469df36a8b7143b6adc4df0736cd1bccffb659831a3bfc" },
      },
      containers = [
        "bans",
        "bans.deny",
      ],
      comments = {
        "bans.deny[crate=\"redb\"]" = [
          {
            within = [
              "reason",
            ],
            slot = "above",
            text = "the store alone opens it",
          },
          {
            within = [
              "reason",
            ],
            slot = "trailing",
            text = "see STORE.md",
          },
        ],
      },
    },
    origins = {
      "bans.deny[crate=\"redb\"]" = "a/a.outputs.\"deny.toml\".bans.deny.redb",
      "bans.deny[crate=\"regex\"]" = "b/b.outputs.\"deny.toml\".bans.deny.regex",
    },
    sources = {
      "bans.deny[crate=\"redb\"]" = 'unregistered,
      "bans.deny[crate=\"regex\"]" = 'unregistered,
    },
    containers = {
      bans = 'Members,
      "bans.deny" = { Keyed = "crate" },
    },
    created = true,
  },
  "lints.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "rust.unsafe_code" = { owned = "84eaf8508143358d8ccb2abbdc547ed1032953a356adb7337a3be83b9ad2ecca" },
      },
      containers = [
        "rust",
      ],
      comments = {
        "rust.unsafe_code" = [
          {
            within = [],
            slot = "above",
            text = "never in this crate",
          },
          {
            within = [],
            slot = "trailing",
            text = "see SECURITY.md",
          },
        ],
      },
    },
    origins = {
      "rust.unsafe_code" = "lints/lints.outputs.\"lints.toml\".rust.unsafe_code",
    },
    sources = {
      "rust.unsafe_code" = 'unregistered,
    },
    containers = {
      rust = 'Members,
    },
    created = true,
  },
  "pinned/bolts.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        size = { owned = "4b227777d4dd1fc61c6f884f48641d02b4d121d3fd328cb08b5531fcacdabf8a" },
      },
    },
    origins = {
      size = "bolts/bolts.size",
    },
    registries = {
      bolts = {
        registry = "bolts",
        commit = "c80a2452ed6c1ab333ae29b334a48ea61e2fa82a",
      },
    },
    created = true,
  },
  "ruff.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "lint.per-file-ignores.\"tests/[ab]*.py\"[=\"S101\"]" = { owned = "cec1097810aed831e36124b362834411ba8e231cadfca87e39d2e1bff9600999" },
        "lint.per-file-ignores.'back\\slash.py'[=\"S103\"]" = { owned = "e392f0217d1d3ccb2cc9eeceec308c773261747f6f22532884c6c756767178fb" },
        "lint.per-file-ignores.'say \"hi\".py'[=\"S102\"]" = { owned = "40432934d385b062b8e2c7dd0345b6c65589f9b73637ba0a4265928f31916033" },
      },
      containers = [
        "lint",
        "lint.per-file-ignores",
        "lint.per-file-ignores.\"tests/[ab]*.py\"",
        "lint.per-file-ignores.'back\\slash.py'",
        "lint.per-file-ignores.'say \"hi\".py'",
      ],
    },
    origins = {
      "lint.per-file-ignores.\"tests/[ab]*.py\"[=\"S101\"]" = "ruff/ruff.outputs.\"ruff.toml\".lint.per-file-ignores.\"tests/[ab]*.py\"",
      "lint.per-file-ignores.'back\\slash.py'[=\"S103\"]" = "ruff/ruff.outputs.\"ruff.toml\".lint.per-file-ignores.\"back\\\\slash.py\"",
      "lint.per-file-ignores.'say \"hi\".py'[=\"S102\"]" = "ruff/ruff.outputs.\"ruff.toml\".lint.per-file-ignores.\"say \\\"hi\\\".py\"",
    },
    sources = {
      "lint.per-file-ignores.\"tests/[ab]*.py\"[=\"S101\"]" = 'unregistered,
      "lint.per-file-ignores.'back\\slash.py'[=\"S103\"]" = 'unregistered,
      "lint.per-file-ignores.'say \"hi\".py'[=\"S102\"]" = 'unregistered,
    },
    containers = {
      lint = 'Members,
      "lint.per-file-ignores" = 'Members,
      "lint.per-file-ignores.\"tests/[ab]*.py\"" = 'Set,
      "lint.per-file-ignores.'back\\slash.py'" = 'Set,
      "lint.per-file-ignores.'say \"hi\".py'" = 'Set,
    },
    created = true,
  },
  "seed.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        a = { seeded = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b" },
      },
    },
    origins = {
      a = "seeded/seeded.outputs.\"seed.toml\".a",
    },
    sources = {
      a = 'unregistered,
    },
    created = true,
  },
  "whole/ci.yml" = {
    registries = {
      ci = {
        registry = "flows",
      },
    },
    text = {
      hash = "80545a2c447537dc7371cbc1235c9908762ea62b9029911a520c178ab8143370",
      origin = "ci/ci.flow",
      source = 'registry,
    },
  },
}
