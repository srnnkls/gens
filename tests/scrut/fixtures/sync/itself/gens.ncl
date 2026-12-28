let tools = import tools in
{ registries.tools.path = "tools" }
& tools.ruff
& { ruff = { line-length = 88, inputs.python = "314" } }
