let gens = import gens in
{ kit = { kit = {
  a | default = 1,
  c | default = 3,
  names | default = ["x"],
  level | default = "warn",
  outputs."m.toml" = {
    a = kit.a,
    names = kit.names,
    rules | gens.Keyed "id" = { one = { level = kit.level } },
  },
} } }
