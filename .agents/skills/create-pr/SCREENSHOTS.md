# Before and after screenshots

A visible change shows a picture of the base beside a picture of the branch. The scripts are in this folder.

## Steps

1. List the views the change shows in: the website page, and each app window in the state that shows it, such as the launcher after `type cal`.
2. Take a before and an after picture of each view, as Website and App say, then Read every picture. Done when each pair shows the change, and every picture holds only the view: no app, file name or clipboard text from this machine.
3. Put the section below in the description, each picture by its path, and pass each file as `--attach <path>` to `gh pr create`, or to `gh pr edit <number>` once the pull request exists. `gh` uploads the file and rewrites its path to the uploaded URL.

```md
## Before and after

Before is <where it comes from>. After is <where it comes from>.

| Before | After |
| --- | --- |
| ![Before](./before.png) | ![After](./after.png) |
```

With several views, add a row per view and name the view in a first column.

## Website

`website.sh <out-dir>` writes `before.png` and `after.png`, full pages at 1280 px wide.

- Before is https://www.1search.app, which main deploys to.
- After is this checkout's `pnpm build`.

## App

`app.py <checkout> <out.png> <control command>...` builds that checkout's app, starts it on an empty data folder, sends the commands and captures its front window. Before comes from a worktree of the merge base:

```sh
base=$(mktemp -d)/base
git worktree add --detach "$base" "$(git merge-base origin/main HEAD)"
app.py "$base" before.png toggle 'type cal'
app.py . after.png toggle 'type cal'
git worktree remove --force "$base"
```

- `toggle` shows the launcher and `type <text>` searches. `Launcher::control` in `app/src/main.rs` has the rest.
- Send the same commands to both checkouts, so the change is the only difference.
- `screencapture` needs the Screen Recording permission for the terminal that runs it.
