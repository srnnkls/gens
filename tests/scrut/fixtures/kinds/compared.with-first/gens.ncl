{
  own.outputs."same.json" = {
    toml = (import "../moved/kinds.toml") == (import "../first/kinds.toml"),
    json = (import "../moved/kinds.json") == (import "../first/kinds.json"),
    yaml = (import "../moved/kinds.yaml") == (import "../first/kinds.yaml"),
  },
}
