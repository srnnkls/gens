let flows = import flows in
{ registries.flows.path = "../flows" } & flows.ci
