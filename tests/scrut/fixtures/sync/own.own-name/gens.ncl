let strict = import strict in
{ registries.strict.path = "../strict" }
& strict.strict
& { strict.data.name = "y" }
