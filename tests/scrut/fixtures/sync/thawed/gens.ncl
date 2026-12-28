let gens = import gens in
{
  own.outputs."Cargo.toml" = {
    bin = gens.freeze [{ name = "serve", path = "serve.rs" }, { name = "old" }],
    features = gens.freeze { default = ["tls"], extra = [] },
  },
}
