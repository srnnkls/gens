let values = import "values.ncl" in
{ own.outputs = { "kinds.toml" = values, "kinds.json" = values, "kinds.yaml" = values } }
