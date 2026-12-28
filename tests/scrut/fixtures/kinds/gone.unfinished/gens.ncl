let gens = import gens in
{ own.outputs = {
  "app.toml" = { port = 80, host = "a", name | gens.Seed = "app" },
  "run.sh" = "go\n",
  "NOTES.md" | gens.Seed = "notes\n",
} }
& {
