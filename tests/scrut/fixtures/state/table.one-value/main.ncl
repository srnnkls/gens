let gens = import gens in
{ table = { table = {
  t | default = 1,
  x | default = "u",
  outputs."m.yml" = { t = table.t },
  outputs."n.yml" = { x = std.string.uppercase table.x },
} } }
