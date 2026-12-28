let gens = import gens in
{
  common = {
    hook | default = import "hk.pkl" as 'Text,
    tools | default = { hk = "1.2.0", pkl = "0.28.0" },
  },
  common.outputs = {
    ".loqui/hk/common.pkl" = common.hook,
    ".config/mise/conf.d/loqui.toml" = { tools = common.tools },
    "NOTES.md" | gens.Seed = "Notes for this repository.\n",
  },
}
