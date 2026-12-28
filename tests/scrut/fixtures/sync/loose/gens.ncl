let loqui = import loqui in
{ registries.loqui.git = "https://github.com/srnnkls/loqui" }
& loqui.rust
& { local = { outputs = { "rustfmt.toml" = { hard_tabs = false } } } }
