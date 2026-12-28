let branch = "main" in
let loqui = import loqui in
{ registries.loqui = { git = "https://github.com/srnnkls/loqui", branch = branch } }
& loqui.rust
