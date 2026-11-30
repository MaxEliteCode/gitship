# gitship

One command to commit, push, and open a PR — or bootstrap a brand-new GitHub repo from an empty folder.

## Install

```bash
cargo install --path .
```

Requires `git` and the [GitHub CLI](https://cli.github.com/) (`gh auth login`).

## Usage

### Ship changes in an existing repo

```bash
gitship "my commit message"     # add all → commit → push → open PR
gitship --no-pr "wip"           # skip the PR step
gitship --reuse-msg             # reuse the previous commit's message
gitship "msg" --dry-run         # preview commands without running them
```

### Create a new GitHub repo from a folder

```bash
mkdir myproject && cd myproject
# add your files
gitship --name myproject              # private repo, "initial commit"
gitship --name myproject --public     # public repo
gitship --name myproject "my msg"     # custom commit message
gitship --name myproject --release --tag 1.1   # repo + tag + GitHub release
```

If the folder is already a git repo, `--name` creates the remote only when no `origin` exists; otherwise it falls back to the normal commit → push → PR flow.

### Tags and releases

```bash
gitship --tag 1.1              # create and push tag 1.1
gitship --release --tag 1.1    # also create a GitHub release for it
```

`--release` requires `--tag`. The tag is created on the current `HEAD` after the commit/push steps.

## How it works

1. Verifies you're inside a git repo (or runs `git init -b main` when `--name` is used)
2. `git add -A` and commits with your message (`initial commit` if the repo has no commits yet)
3. Pushes the current branch to `origin`
4. Opens a PR with `gh pr create`, auto-detecting the base branch — skipped when you're on the default branch
5. If `--tag` is passed, creates and pushes the tag at the current `HEAD`; `--release` also creates a GitHub release for it

With `--name`, step 3 becomes `gh repo create NAME --private --source=. --remote=origin --push`.
