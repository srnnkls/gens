let base = import base in
{ tool = { outputs = { "rustfmt.toml" = base.format } } }
