let tools = import tools in
{ registries.tools.path = "tools" } & tools.fmt & tools.lint
