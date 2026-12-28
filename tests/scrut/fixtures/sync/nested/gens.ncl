let extra = import extra in
{ registries.extra.path = "../extra" }
& extra.tool
