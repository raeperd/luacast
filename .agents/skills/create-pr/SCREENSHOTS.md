# Before and after screenshots

A visible change shows a picture of the base beside a picture of the branch. The scripts are in this folder.

## Steps

1. List the views the change shows in: the website page, and each app window in the state that shows it, such as the launcher after `type cal`, or the use that shows its motion, such as typing `cal` one letter at a time.
2. Take a before and an after picture of each view, as Website and App say, then Read every picture. Read a recording through its frames: `ffmpeg -i before.gif frames/%03d.png`, then the frames around each command. Done when each pair shows the change, and every picture holds only the view: no app, file name or clipboard text from this machine.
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

Motion is a recording: name the output `.gif` and put the commands to record after `--`. The commands before it set the window up and settle; the recording starts there and sends the rest 300 ms apart, like typing:

```sh
app.py "$base" before.gif toggle 'type c' -- 'type ca' 'type cal' 'type cale' 'type calen' 'type calend'
app.py . after.gif toggle 'type c' -- 'type ca' 'type cal' 'type cale' 'type calen' 'type calend'
```

- `toggle` shows the launcher and `type <text>` searches. `Launcher::control` in `app/src/main.rs` has the rest.
- Send the same commands to both checkouts, so the change is the only difference.
- `screencapture` needs the Screen Recording permission for the terminal that runs it.
- A recording keeps the window's rectangle from where the setup settled, so settle it at the size it records at: `type c` before `--` opens the results.
- A flicker of a few milliseconds lands in the frames after some commands, not all: record five or more.
- A recording needs `ffmpeg` (`brew install ffmpeg`). Say in the description that it is scripted, commands 300 ms apart.
