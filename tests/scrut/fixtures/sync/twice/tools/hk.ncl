{
  hk = {
    name | default = "hk",
    jobs | default = 4,
    stash | default = false,
    skip | default = ["merge", "rebase"],
    outputs."hk.json" = { name = hk.name, jobs = hk.jobs, stash = hk.stash, skip = hk.skip },
    outputs."hk.txt" = "%{hk.name}\n",
  },
}
