# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.4](https://github.com/srnnkls/gens/compare/v0.4.3...v0.4.4) - 2026-12-23

### Bug Fixes

- Record what a sync wrote before it stopped ([#66](https://github.com/srnnkls/gens/pull/66))

### Miscellaneous Tasks

- Build the Apple Silicon release on GitHub's Intel Macs ([#64](https://github.com/srnnkls/gens/pull/64))


## [0.4.3](https://github.com/srnnkls/gens/compare/v0.4.2...v0.4.3) - 2026-12-23

### Features

- Let a package change what kind of value it declares ([#62](https://github.com/srnnkls/gens/pull/62))

### Bug Fixes

- Let --replace leave what a project added to a list ([#61](https://github.com/srnnkls/gens/pull/61))


## [0.4.2](https://github.com/srnnkls/gens/compare/v0.4.1...v0.4.2) - 2026-12-23

### Bug Fixes

- Let a value gens wrote turn into a list or table ([#59](https://github.com/srnnkls/gens/pull/59))


## [0.4.1](https://github.com/srnnkls/gens/compare/v0.4.0...v0.4.1) - 2026-12-23

### Features

- Ask for the values packages leave to the project in gens init ([#56](https://github.com/srnnkls/gens/pull/56))
- Own each table of a list on its own with gens.Keyed ([#54](https://github.com/srnnkls/gens/pull/54))

### Bug Fixes

- Read outputs written under a file's path ([#58](https://github.com/srnnkls/gens/pull/58))
- Find the table of a keyed list a position in an editor lies in ([#55](https://github.com/srnnkls/gens/pull/55))
- Keep the lineage of values under keys with brackets or quotes ([#52](https://github.com/srnnkls/gens/pull/52))


## [0.4.0](https://github.com/srnnkls/gens/compare/v0.3.4...v0.4.0) - 2026-12-22

### Features

- [**breaking**] Refuse settings of gens.ncl that nothing reads ([#50](https://github.com/srnnkls/gens/pull/50))

### Documentation

- Drop the design studies and correct the README examples ([#49](https://github.com/srnnkls/gens/pull/49))

### Miscellaneous Tasks

- Build without incremental artifacts ([#51](https://github.com/srnnkls/gens/pull/51))
- Restore the mise and rust caches only on GitHub-hosted runners ([#48](https://github.com/srnnkls/gens/pull/48))
- Find the built binary under CARGO_TARGET_DIR ([#46](https://github.com/srnnkls/gens/pull/46))


## [0.3.4](https://github.com/srnnkls/gens/compare/v0.3.3...v0.3.4) - 2026-12-21

### Miscellaneous Tasks

- Run the macOS gate on the mini ([#41](https://github.com/srnnkls/gens/pull/41))


## [0.3.3](https://github.com/srnnkls/gens/compare/v0.3.2...v0.3.3) - 2026-12-21


## [0.3.2](https://github.com/srnnkls/gens/compare/v0.3.1...v0.3.2) - 2026-12-20

### Features

- Serve gens.paths, a pattern's matched paths without their texts ([#21](https://github.com/srnnkls/gens/pull/21))

### Miscellaneous Tasks

- Take loqui d4b36a6 and need gens 0.3.1, which pins no core ([#38](https://github.com/srnnkls/gens/pull/38))


## [0.3.1](https://github.com/srnnkls/gens/compare/v0.3.0...v0.3.1) - 2026-12-18

### Features

- Serve the oldest gens a project allows as gens.min_version, keeping gens.needs ([#36](https://github.com/srnnkls/gens/pull/36))


## [0.3.0](https://github.com/srnnkls/gens/compare/v0.2.3...v0.3.0) - 2026-12-18

### Features

- [**breaking**] Build gens's core library into gens, and name the oldest gens a project allows ([#35](https://github.com/srnnkls/gens/pull/35))
- [**breaking**] Keep a seeded file on its seed until the project edits it ([#31](https://github.com/srnnkls/gens/pull/31))


## [0.2.3](https://github.com/srnnkls/gens/compare/v0.2.2...v0.2.3) - 2026-12-17

### Bug Fixes

- Let gens init leave out an optional gens.Init value the host cannot fill, and name the remedies ([#30](https://github.com/srnnkls/gens/pull/30))

### Miscellaneous Tasks

- Take loqui 4b1c720, leave home and git config to the scrut shell ([#29](https://github.com/srnnkls/gens/pull/29))
- Take loqui d4da3b8 and gens 0.2.2, lock tools in mise.lock ([#27](https://github.com/srnnkls/gens/pull/27))


## [0.2.2](https://github.com/srnnkls/gens/compare/v0.2.1...v0.2.2) - 2026-12-15

### Bug Fixes

- Take a registry entry only when gens.ncl merges it ([#26](https://github.com/srnnkls/gens/pull/26))

### Miscellaneous Tasks

- Take loqui's scrut shell and gens 0.2.1 ([#24](https://github.com/srnnkls/gens/pull/24))


## [0.2.1](https://github.com/srnnkls/gens/compare/v0.2.0...v0.2.1) - 2026-12-15

### Features

- Make a file written whole executable with `| gens.Executable` on its outputs key ([#22](https://github.com/srnnkls/gens/pull/22))

### Bug Fixes

- Stop gens.glob at nested repositories other than declared submodules ([#20](https://github.com/srnnkls/gens/pull/20))


## [0.2.0](https://github.com/srnnkls/gens/compare/v0.1.20...v0.2.0) - 2026-12-14

### Features

- [**breaking**] Trace values to where they come from with `gens trace` ([#19](https://github.com/srnnkls/gens/pull/19))
- [**breaking**] Refuse a constant in a package's outputs, which no project can override

### Miscellaneous Tasks

- Take loqui 987a047 ([#18](https://github.com/srnnkls/gens/pull/18))
- Take gens 0.1.20


## [0.1.20](https://github.com/srnnkls/gens/compare/v0.1.19...v0.1.20) - 2026-12-14

### Bug Fixes

- Answer the packages last resolved when gens resolve fails, so nls keeps finding a project's imports

### Miscellaneous Tasks

- Take gens 0.1.19


## [0.1.19](https://github.com/srnnkls/gens/compare/v0.1.18...v0.1.19) - 2026-12-13

### Features

- Publish gens lsp's errors with ranges from open buffers, leaving nls only gens.ncl's own static errors

### Documentation

- Decide who reports errors on gens.ncl

### Miscellaneous Tasks

- Take gens 0.1.18


## [0.1.18](https://github.com/srnnkls/gens/compare/v0.1.17...v0.1.18) - 2026-12-13

### Features

- Serve nls as a package driver registered once per machine
- Let gens lsp serve Nickel files beside nls, and evaluate as you type
- Answer the Nickel language server how gens resolves a project's imports

### Bug Fixes

- Refuse a gens.lock pinning gens's core at another gens

### Documentation

- Decide how stock nls serves gens files beside gens lsp

### Miscellaneous Tasks

- Take loqui 613f0bb: gens installed globally, the gate's steps as layers


## [0.1.17](https://github.com/srnnkls/gens/compare/v0.1.16...v0.1.17) - 2026-12-09

### Features

- Add gens lsp: provenance on hover, definitions, errors in gens.ncl

### Bug Fixes

- Let gens lsp answer on a key holding units
- Name the unit where an enum value fails in a data file

### Testing

- Keep scrut's git off the repo a hook runs in

### Miscellaneous Tasks

- Take serde 1.0.230 over the yanked 1.0.229
- Take gens 0.1.16 and loqui's license terms


## [0.1.16](https://github.com/srnnkls/gens/compare/v0.1.15...v0.1.16) - 2026-12-07

### Features

- Let gens init --set PATH:=TERM set a Nickel term


## [0.1.15](https://github.com/srnnkls/gens/compare/v0.1.14...v0.1.15) - 2026-12-07

### Features

- Write values gens init fills as Nickel, keeping enum variants

### Miscellaneous Tasks

- Take serde_json 1.0.157 for RUSTSEC-2026-0649 and -0650
- Sync onto loqui d512a32, with gens 0.1.14


## [0.1.14](https://github.com/srnnkls/gens/compare/v0.1.13...v0.1.14) - 2026-12-06

### Bug Fixes

- Release a file written whole once an output writes values into it

### Miscellaneous Tasks

- Sync onto loqui 37e6f18, gating pushes with the local check
- Sync onto loqui e51488a, with gens 0.1.13 and the CI replay


## [0.1.13](https://github.com/srnnkls/gens/compare/v0.1.12...v0.1.13) - 2026-12-06

### Bug Fixes

- Let --adopt replace a hand-written scalar with a declared table

### Testing

- Count sync outcomes the same with GNU and BSD uniq

### Miscellaneous Tasks

- Install clippy and rustfmt with mise's rust, from loqui


## [0.1.12](https://github.com/srnnkls/gens/compare/v0.1.11...v0.1.12) - 2026-12-06

### Bug Fixes

- Let --adopt replace a comment its data file replaces
- Write no comments into strict JSON files

### Miscellaneous Tasks

- Install clippy and rustfmt with the pinned toolchain
- Take the compiler pin from loqui's rust.tools.rust


## [0.1.11](https://github.com/srnnkls/gens/compare/v0.1.10...v0.1.11) - 2026-12-05

### Miscellaneous Tasks

- Pin the toolchain rust-version names, for release builds on older runners


## [0.1.10](https://github.com/srnnkls/gens/compare/v0.1.9...v0.1.10) - 2026-12-05

### Features

- Carry the comments of YAML and TOML data files into the files gens writes

### Bug Fixes

- Write a null where the file's format has one

### Miscellaneous Tasks

- Release by git tag only; gens is not on crates.io
- Take loqui's packages through gens instead of phora
- Depend on phora 0.6.1

