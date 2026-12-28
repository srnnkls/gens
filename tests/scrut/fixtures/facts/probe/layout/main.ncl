let gens = import gens in
{
  layout = {
    outputs = {
      "members.json" = { members = gens.facts.cargo.members, binaries = gens.facts.cargo.binaries },
    },
  },
}
