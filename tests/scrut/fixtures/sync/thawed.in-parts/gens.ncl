let gens = import gens in
{
  own.outputs."Cargo.toml" = {
    bin | gens.Keyed "name" = { serve.path = "serve.rs", work.path = "work.rs" },
    features.default = ["tls"],
  },
}
