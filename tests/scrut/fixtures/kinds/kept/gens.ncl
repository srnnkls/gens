let registry = import registry in
{ registries.registry.path = "../registry" } & registry.lint
