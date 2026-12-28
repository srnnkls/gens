{ page = { page = {
  team | String,
  dir | default = "teams",
  tags | default = ["core"],
  notice | default = "internal\n",
  outputs = {
    "owners.json" = { team = page.team, link = "/%{page.dir}/%{page.team}", tags = page.tags },
    "notice.txt" = page.notice,
  },
} } }
