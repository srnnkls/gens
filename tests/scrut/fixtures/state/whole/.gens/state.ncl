# Written by gens sync: what it wrote into each file, and where each value came from.
{
  "m.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        a = { owned = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b" },
        "names[=\"x\"]" = { owned = "ba2df4903a2c14e86dc3bcca58911b44ac1d2514b7227bf6eb08cfb978f55a1b" },
        "rules[id=\"one\"]" = { owned = "65be9cdcd5b786426b266b180d17be57f37d4afc0855d5b4978d8e78d11f80a6" },
        "t.c" = { owned = "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce" },
      },
      containers = [
        "names",
        "rules",
        "t",
      ],
    },
    origins = {
      a = "kit/kit.a",
      "names[=\"x\"]" = "kit/kit.names",
      "rules[id=\"one\"]" = "kit/kit.outputs.\"m.toml\".rules.one",
      "t.c" = "kit/kit.c",
    },
    registries = {
      kit = {
        registry = "kit",
      },
    },
    created = true,
  },
}
