let tools = import tools in
{ registries.tools.path = "../tools" }
& { ruff = tools.ruff.ruff & { line-length = 120 } }
