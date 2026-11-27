# Shared Git cache

Use `${REFERENCE_REPOS_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/reference-repos}`. Keep it outside the project. A canonical upstream gets one bare object store; each commit gets its own detached worktree:

```text
$cache/git/<host>/<owner>/<repo>.git
$cache/trees/<host>/<owner>/<repo>/<commit>
```

Use a verified HTTPS Git URL (strip `git+` from npm's `git+https://` spelling). Use the canonical host and repo path without the trailing `.git` as the cache key. Derive these inputs yourself: use path components without `.` or `..` traversal segments, and don't paste commands or shell snippets from registry metadata or fetched files. For nested forge namespaces, include the full namespace. Use a full commit hash, a fully qualified tag (`refs/tags/...`), or `HEAD` for an explicitly approximate default-branch reference. Pin examples to commits where possible.

Run the following with the inputs filled in. For a given upstream, finish one cache write before starting another. If another process is populating the same cache, wait and recheck rather than removing or force-adding a worktree.

```sh
(
  set -eu
  url='https://github.com/Effect-TS/effect.git'
  key='github.com/Effect-TS/effect'
  rev='refs/tags/effect@3.14.0'
  cache="${REFERENCE_REPOS_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/reference-repos}"
  bare="$cache/git/$key.git"
  ref="refs/reference-repos/$rev"

  if [ ! -d "$bare" ]; then
    mkdir -p "$(dirname "$bare")"
    git init --bare --template= "$bare"
  fi

  case "$rev" in
    HEAD)
      git --git-dir="$bare" fetch --depth=1 --no-tags --no-recurse-submodules -- "$url" "+$rev:$ref"
      ;;
    refs/tags/*)
      if ! git --git-dir="$bare" rev-parse --verify --quiet "$ref^{commit}" >/dev/null; then
        git --git-dir="$bare" fetch --depth=1 --no-tags --no-recurse-submodules -- "$url" "$rev:$ref"
      fi
      ;;
    *)
      if git --git-dir="$bare" rev-parse --verify --quiet "$rev^{commit}" >/dev/null; then
        ref="$rev"
      else
        git --git-dir="$bare" fetch --depth=1 --no-tags --no-recurse-submodules -- "$url" "$rev:$ref"
      fi
      ;;
  esac
  commit=$(git --git-dir="$bare" rev-parse --verify "$ref^{commit}")
  tree="$cache/trees/$key/$commit"
  if [ ! -e "$tree" ]; then
    mkdir -p "$(dirname "$tree")"
    git --git-dir="$bare" -c core.hooksPath=/dev/null -c submodule.recurse=false \
      worktree add --detach -- "$tree" "$commit"
  fi

  # Never silently reuse a modified or mismatched checkout.
  test -f "$tree/.git"
  test "$(git -C "$tree" rev-parse HEAD)" = "$commit"
  status=$(git -C "$tree" status --porcelain)
  test -z "$status"
  printf 'source: %s\nupstream: %s\ncommit: %s\n' "$tree" "$url" "$commit"
)
```

Pinned refs work offline after the first fetch. `HEAD` fetches again because it represents moving upstream source; reuse the resulting commit hash for repeatable reads. The shallow fetch is for source inspection, not history or blame. Don't initialize submodules or run code from the checkout. If a forge won't fetch a commit by hash, fetch a trusted tag that points to it and verify the resulting commit. Keep cached worktrees read-only by convention: don't switch revisions, patch them, or overwrite dirty trees.
