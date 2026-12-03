# Fixed names in Cargo projects.
{
  # The manifest Cargo reads in every crate directory, the project root included.
  manifest = "Cargo.toml",

  # The names rustfmt reads its configuration from, conventional one first.
  rustfmt_configs = ["rustfmt.toml", ".rustfmt.toml"],
}
