let loqui = import loqui in
{ registries.loqui.git = "https://github.com/srnnkls/loqui" }
& loqui.rust
& {
  layouts."Cargo.toml".lints = 'package,
}
