# The loqui Rust setup: its data, and the files `outputs` places it in, written as for a single
# crate. A project merges it and customizes the data: a plain field extends a value, `| force`
# overrides one.
let core = import core in
{
  rust = {
    lints = import "lints.toml",
    package = { edition = "2024", rust-version = "1.98.1" },
    resolver = "3",
    release = { lto = "thin", codegen-units = 1 },
    format = import "rustfmt.toml",
    toolchain = { channel | core.Seed = "1.100.1", components = ["clippy", "rustfmt"] },
    deny = import "deny.toml",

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
