let loqui = import loqui in
{ registries.loqui.path = "../loqui" }
& loqui.rust
& {
  licence.spdx = "MIT",
  crago.lints.clippy = {
    todo = "warn",
    unwrap_used = "deny",
  },
  verbose = true,
}
