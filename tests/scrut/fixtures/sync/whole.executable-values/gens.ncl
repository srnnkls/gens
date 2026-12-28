let gens = import gens in
{ tools = { outputs = { "tools.toml" | gens.Executable = { a = 1 } } } }
