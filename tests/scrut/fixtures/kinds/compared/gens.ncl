{
  own.outputs."same.json" = {
    toml = (import "../moved/kinds.toml") == (import "../fresh/kinds.toml"),
    json = (import "../moved/kinds.json") == (import "../fresh/kinds.json"),
    yaml = (import "../moved/kinds.yaml") == (import "../fresh/kinds.yaml"),
  },
}
