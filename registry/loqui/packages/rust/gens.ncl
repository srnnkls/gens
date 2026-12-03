# The loqui Rust setup. A project merges it and customizes it: a plain field extends a value,
# `| force` overrides one. Data lives in fields of `rust`; `values` places it, one part per
# concern, each part a record of project files.
let core = import "core.ncl" in
let cargo = import "rust/cargo.ncl" in
let rustfmt = import "rust/rustfmt.ncl" in
{
  project | not_exported,

  rust = {
    options.lints | [| 'workspace, 'package |] | default = 'workspace,

    lints = core.mergeable (import "lints.toml"),
    package = { edition = "2024", rust-version = "1.98.1" },
    format = core.mergeable (import "rustfmt.toml"),
    toolchain = { channel | core.Seed = "1.100.1", components = ["clippy", "rustfmt"] },
    release = { lto = "thin", codegen-units = 1 },
    deny = core.mergeable (import "deny.toml"),

    inputs = cargo.inputs project.files @ rustfmt.inputs project.files,

    values =
      let selected = cargo.select project.files in
      let is_workspace = cargo.is_workspace project.files in
      {
        # A single crate keeps the table in `[lints]`. A workspace keeps it in
        # `[workspace.lints]` for its members to use, or, with `options.lints = 'package`, in
        # every member's `[lints]`.
        lints = core.place selected (
          if !is_workspace then
            { root = { lints = rust.lints } }
          else if rust.options.lints == 'workspace then
            { root = { workspace.lints = rust.lints }, members = { lints.workspace = true } }
          else
            { members = { lints = rust.lints } }
        ),

        # Edition and MSRV once: in `[workspace.package]` for the members to take, or in a
        # single crate's `[package]`.
        package = core.place selected (
          if is_workspace then
            {
              root = { workspace = { resolver = "3", package = rust.package } },
              members = { package = std.record.map (fun _ _ => core.freeze { workspace = true }) rust.package },
            }
          else
            { root = { package = rust.package } }
        ),

        # Cargo reads profiles from the root manifest only.
        profile = core.place selected { root = { profile.release = rust.release } },

        format = core.place (rustfmt.select project.files) { config = rust.format },

        toolchain = { "rust-toolchain.toml" = { toolchain = rust.toolchain } },

        deny = { "deny.toml" = rust.deny },
      },
  },
}
