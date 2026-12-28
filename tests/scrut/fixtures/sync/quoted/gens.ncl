{
  ruff.outputs."ruff.toml".lint.per-file-ignores = {
    "tests/[ab]*.py" = ["S101"],
    "say \"hi\".py" = ["S102"],
    "back\\slash.py" = ["S103"],
  },
}
