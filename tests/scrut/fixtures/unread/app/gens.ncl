let loqui = import loqui in
{ registries.loqui.path = "../loqui" }
& loqui.rust
& { rust.lints.clippy.todo = "warn", license = { spdx = "MIT", private = false } }
