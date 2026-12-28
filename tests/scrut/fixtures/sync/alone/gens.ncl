let gens = import gens in
{
  own.outputs."a.toml".lints = {
    workspace = gens.alone "it stands alone" true,
    clippy = gens.freeze { all = "deny" },
  },
}
