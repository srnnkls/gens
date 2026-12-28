let gens = import gens in
{
  ty =
    gens.defaults { rules.all = "error" }
    & { held | default = { by = [ty] }, outputs = { "ty.toml" = ty } },
}
