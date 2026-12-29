# Copies of the workflow's skills

The skills that `CLAUDE.md` asks for, for sessions where their plugins are not installed (cloud containers). An installed plugin wins over its copy. The files are unchanged; to update one, copy it again from its source and change the commit here.

| Folder | Source | Commit | License |
| --- | --- | --- | --- |
| `pstack` | https://github.com/cursor/plugins (`pstack`) | 21a2ea88a5d73022a8f8079f6a710399e343113b | MIT |
| `cursor-team-kit` | https://github.com/cursor/plugins (`cursor-team-kit`), only `deslop` | 21a2ea88a5d73022a8f8079f6a710399e343113b | MIT |
| `caveman` | https://github.com/JuliusBrussee/caveman, only the main skill | 95227c7c981aa64e97c2398cb3d704e2612fe4b7 | Apache-2.0 |
| `ponytail` | https://github.com/DietrichGebert/ponytail, only the main skill | c01848810e995f356b91dfcf5d1d24fa8c5dda67 | MIT |

Left out of `pstack`: the `statechart`, `ketchup-video` and `make-bot-ui` skills, the pull request and worktree scripts of `poteto-mode`, the automations, the guide and the pictures. This repo's workflow uses none of them.
