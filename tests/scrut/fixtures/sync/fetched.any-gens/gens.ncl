let loqui = import loqui in
{ gens = "0.1", registries.loqui.git = "https://git.test/loqui-git" }
& loqui.rust
