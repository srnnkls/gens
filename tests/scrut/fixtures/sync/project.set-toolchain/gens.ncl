let loqui = import loqui in
{ registries.loqui.git = "https://github.com/srnnkls/loqui" }
& loqui.rust
& {
  rust.lints.clippy.todo = "warn",
  rust.lints.clippy.print_stdout = "deny",
  rust.toolchain.channel = "1.101.0",
}
