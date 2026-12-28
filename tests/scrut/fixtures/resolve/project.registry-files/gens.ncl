let loqui = import loqui in
{ registries.loqui.git = "https://git.test/loqui-git" }
& loqui.rust
& { registries.files.path = "../loqui-path" }
