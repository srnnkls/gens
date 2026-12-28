let tools = import tools in
{ registries.tools.path = "../tools" }
& tools.held & { ty.held = "nothing" }
