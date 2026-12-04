# The loqui Rust setup: its data, and the files `outputs` places it in, written as for a single
# crate. Every value is a default, so a project merges the package and overrides any value with a
# plain field at the same path, or extends a table with new ones.
let gens = import gens in
{
  rust =
    gens.defaults {
      lints = import "lints.toml",
      package = { edition = "2024", rust-version = "1.98.1" },
      resolver = "3",
      release = { lto = "thin", codegen-units = 1 },
      format = import "rustfmt.toml",
      toolchain.components = ["clippy", "rustfmt"],
      deny = import "deny.toml",
    }
    & {
      toolchain.channel | gens.Seed | default = "1.100.1",

      outputs = {
        "Cargo.toml" = {
          lints = rust.lints,
          package = rust.package,
          workspace.resolver = rust.resolver,
          profile.release = rust.release,
        },
        "rustfmt.toml" = rust.format,
        "rust-toolchain.toml" = { toolchain = rust.toolchain },
        "deny.toml" = rust.deny,
      },
    },
}
