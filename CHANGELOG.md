# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.5.3](https://github.com/srnnkls/gens/compare/v0.5.2...v0.5.3) - 2026-12-28

### Bug Fixes

- *(init)* Keep gens.ncl's indentation when a value is filled again ([#134](https://github.com/srnnkls/gens/pull/134))

### Testing

- Load every suite's projects from files ([#132](https://github.com/srnnkls/gens/pull/132))


## [0.5.2](https://github.com/srnnkls/gens/compare/v0.5.1...v0.5.2) - 2026-12-28

### Features

- Share one version between registries asking in different ranges ([#131](https://github.com/srnnkls/gens/pull/131))
- Name a newer version than the one an update takes ([#130](https://github.com/srnnkls/gens/pull/130))

### Miscellaneous Tasks

- Take loqui 0.6 by version range


## [0.5.1](https://github.com/srnnkls/gens/compare/v0.5.0...v0.5.1) - 2026-12-27

### Features

- Take a registry at the newest tag in a version range


## [0.5.0](https://github.com/srnnkls/gens/compare/v0.4.7...v0.5.0) - 2026-12-27

### Features

- Own keyed lists inside tables, and let packages share a table ([#124](https://github.com/srnnkls/gens/pull/124))
- [**breaking**] Own each field of a table in a keyed list on its own ([#121](https://github.com/srnnkls/gens/pull/121))

### Bug Fixes

- Keep the formatting of a YAML file gens writes into ([#125](https://github.com/srnnkls/gens/pull/125))
- Trace the tables an older gens recorded whole field by field ([#122](https://github.com/srnnkls/gens/pull/122))

### Miscellaneous Tasks

- Take loqui 9a84025 ([#123](https://github.com/srnnkls/gens/pull/123))
- Take loqui 6e16ba2 ([#119](https://github.com/srnnkls/gens/pull/119))


## [0.4.7](https://github.com/srnnkls/gens/compare/v0.4.6...v0.4.7) - 2026-12-26

### Bug Fixes

- Trace a list two entries share to the line it is declared on ([#118](https://github.com/srnnkls/gens/pull/118))
- End the sync of a package written whole that is taken as a field ([#117](https://github.com/srnnkls/gens/pull/117))

### Miscellaneous Tasks

- Build the macOS releases on the mini ([#116](https://github.com/srnnkls/gens/pull/116))
- Extend loqui's license list instead of repeating it ([#114](https://github.com/srnnkls/gens/pull/114))


## [0.4.6](https://github.com/srnnkls/gens/compare/v0.4.5...v0.4.6) - 2026-12-26

### Features

- Leave inputs and outputs out of a package written whole ([#107](https://github.com/srnnkls/gens/pull/107))

### Bug Fixes

- Credit a package taken under another name to its registry ([#113](https://github.com/srnnkls/gens/pull/113))
- Refuse a field of a package merged through a let or an import ([#112](https://github.com/srnnkls/gens/pull/112))
- Credit a package taken as a field to its registry ([#108](https://github.com/srnnkls/gens/pull/108))
- Trace a package two entries share to the line it declares a value on ([#110](https://github.com/srnnkls/gens/pull/110))
- Refuse a field of a package merged by itself ([#106](https://github.com/srnnkls/gens/pull/106))

### Miscellaneous Tasks

- Take loqui ff791c7 ([#109](https://github.com/srnnkls/gens/pull/109))


## [0.4.5](https://github.com/srnnkls/gens/compare/v0.4.4...v0.4.5) - 2026-12-25

### Features

- Merge a package's changes into an edited file with gens sync --merge ([#57](https://github.com/srnnkls/gens/pull/57))

### Bug Fixes

- Keep in .gens/state.ncl only what gens reads ([#105](https://github.com/srnnkls/gens/pull/105))
- Refuse a gens.Init default beyond the range of a float ([#103](https://github.com/srnnkls/gens/pull/103))
- Refresh a value named twice, or inside another one named, once ([#97](https://github.com/srnnkls/gens/pull/97))
- Leave a file's date to --replace, which --keep turned into a string ([#86](https://github.com/srnnkls/gens/pull/86))
- Call a deleted value or file deleted while gens.ncl does not evaluate ([#81](https://github.com/srnnkls/gens/pull/81))
- Sync a git registry whose directory is written two ways ([#74](https://github.com/srnnkls/gens/pull/74))
- Say that `gens` is a version when gens.ncl gives it a number ([#73](https://github.com/srnnkls/gens/pull/73))
- Keep a .jsonc file's values and names with a dot in gens.ncl ([#71](https://github.com/srnnkls/gens/pull/71))
- Hover by the unsaved text of a file written whole ([#70](https://github.com/srnnkls/gens/pull/70))
- Fetch a git registry that another registry declares ([#68](https://github.com/srnnkls/gens/pull/68))

### Refactor

- Read git's settings in gens-git and write gens.host in gens-nickel ([#102](https://github.com/srnnkls/gens/pull/102))
- Make gens-editor a core without the standard library ([#101](https://github.com/srnnkls/gens/pull/101))
- Name what an editor's session waits for as a field of its step ([#100](https://github.com/srnnkls/gens/pull/100))
- Find the keys at a position of a data file in gens-formats ([#99](https://github.com/srnnkls/gens/pull/99))
- Make gens-project a core without the standard library ([#98](https://github.com/srnnkls/gens/pull/98))
- Name what gens init asks for as a field of its step ([#96](https://github.com/srnnkls/gens/pull/96))
- Match the patterns packages look up in gens-files ([#95](https://github.com/srnnkls/gens/pull/95))
- Keep the numbers of a value in gens.ncl without serde_json ([#94](https://github.com/srnnkls/gens/pull/94))
- Decide in the core what a sync writes next and what it records ([#93](https://github.com/srnnkls/gens/pull/93))
- Name what a sync looks up as a field of its step ([#92](https://github.com/srnnkls/gens/pull/92))
- Tell the --keep flag from what it set to keep ([#90](https://github.com/srnnkls/gens/pull/90))
- Make gens-outputs a core without the standard library ([#89](https://github.com/srnnkls/gens/pull/89))
- Plan and write data files in a crate of their own ([#88](https://github.com/srnnkls/gens/pull/88))
- Record what gens wrote in types of its own ([#87](https://github.com/srnnkls/gens/pull/87))
- Give declared and held values types of gens's own ([#85](https://github.com/srnnkls/gens/pull/85))
- Read and write the addresses of values in gens-outputs itself ([#84](https://github.com/srnnkls/gens/pull/84))
- Hold a project's file by its path as text ([#83](https://github.com/srnnkls/gens/pull/83))
- Give the cores a type of their own for a file of this machine ([#82](https://github.com/srnnkls/gens/pull/82))
- Record each written value once, with where it came from ([#80](https://github.com/srnnkls/gens/pull/80))
- Name the variants of gens's own enums where a match hid them ([#79](https://github.com/srnnkls/gens/pull/79))
- Give a traced unit and a traced file each their own type ([#78](https://github.com/srnnkls/gens/pull/78))
- Hold gens-registries to the rules of a pure crate ([#76](https://github.com/srnnkls/gens/pull/76))
- Give Nickel a crate of its own ([#72](https://github.com/srnnkls/gens/pull/72))
- Tell values and whole files apart in every type ([#69](https://github.com/srnnkls/gens/pull/69))

### Testing

- Keep a file that holds something of the project's, and name the first failure ([#104](https://github.com/srnnkls/gens/pull/104))

### Miscellaneous Tasks

- Check gens-registries as a core with loqui's gate ([#77](https://github.com/srnnkls/gens/pull/77))
- Make the repository a workspace that denies I/O outside the binary ([#67](https://github.com/srnnkls/gens/pull/67))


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

