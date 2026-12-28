let tools = import tools in
{ registries.tools.path = "../tools" }
& { ty = tools.held.ty }
