let needy = import needy in
{ registries.needy.path = "../registry" }
& needy.ci
