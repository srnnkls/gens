let hooks = import hooks in
{ registries.hooks.path = "../hooks" }
& hooks.pre-commit
& { pre-commit.repos."https://ruff.test".hooks.format.stages = ["pre-push"] }
