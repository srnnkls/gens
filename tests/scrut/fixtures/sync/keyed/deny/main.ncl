let gens = import gens in
{
  cargo-deny =
    gens.defaults (import "deny.toml")
    & {
      bans.deny | gens.Keyed "crate" | optional,
      outputs = { "deny.toml" = { bans = cargo-deny.bans } },
    },
}
