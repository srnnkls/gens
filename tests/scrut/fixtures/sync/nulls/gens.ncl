{
  ci.outputs.".github/workflows/ci.yml" = {
    on = { pull_request = null, push.branches = ["main"] },
  },
}
