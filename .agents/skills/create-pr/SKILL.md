---
name: create-pr
description: Open a pull request in this repo, or update its description after a push. Use when a branch is ready to hand over.
---

The reader is the one developer of this repo, who decides from the description alone whether to merge. So the description says what changed, shows it when it can be seen, and separates what ran from what was only read.

## Steps

1. Read `git diff origin/main... --stat`. Done when the diff fits the size `AGENTS.md` allows, or is split into a stack.
2. Run the checks `AGENTS.md` names for the files in that stat. Done when each passed on the head commit, or you can say why one did not run.
3. Find the visible changes: each file in the stat under `website/src`, and each file under `app/` that changes what a window draws, such as a row's text, an icon, a size or a colour, or its motion while in use, such as a flicker, a jump or rows reordering as you type. With one or more, make the pictures as [SCREENSHOTS.md](SCREENSHOTS.md) says: a still for a look, a recording for motion. Done when every such file maps to a before and after pair, or the stat has none.
4. Write the description in the shape below, then push the branch and open a draft pull request. Its base is main, or the layer below in a stack.
5. Done when `gh pr checks <number>` shows every check passing, and each picture in `gh pr view <number> --json body` is a `https://github.com/user-attachments/` URL.

After a later push, run the steps again for what the push changed: new pictures for a view that changed again, and `## Verified` on the new head.

## Shape

The description fits on one screen: about 15 lines, apart from the pictures. #161 is the model.

- Title: one sentence that starts with a verb and says what the change does, such as `Remove the double-tap hotkey and the keyboard event tap it needed`. It becomes the commit subject on main.
- In a stack, the first line places the layer: `Layer 5 of 6. Stacked on #153.`
- Opening: one or two sentences with the fact that prompted the change, such as `The README goes from 113 lines to 44`.
- Then three to five bullets of what changes, one line each. Files that serve one purpose share a bullet.
- `## Before and after`: the pictures of step 3.
- `## After merge` or `## API change`, when the reader must do or know something apart from the diff.
- `## Verified`: one line for what ran and passed, with the commit. Then one line per claim that comes from reading only: `I did not test <what>`.
