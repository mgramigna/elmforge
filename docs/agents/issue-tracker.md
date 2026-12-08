# Issue tracker: GitHub

Track issues and specs in [mgramigna/elmforge](https://github.com/mgramigna/elmforge). Run `gh` from this checkout and confirm that `gh repo view` resolves to `mgramigna/elmforge` before changing issues. Never file Elmforge work in another repository.

## Issue operations

- **Publish a spec or ticket**: `gh issue create --title "..." --body "..."`. Use a heredoc for multiline bodies.
- **Fetch a ticket**: `gh issue view <number> --json number,title,body,labels,comments`.
- **List tickets**: `gh issue list --state open --json number,title,body,labels,comments`. Add `--label` or change `--state` as needed.
- **Link a child ticket**: `gh issue create --parent <parent> ...` or `gh issue edit <parent> --add-sub-issue <child>` (`gh` 2.94+). If sub-issues aren't available, add the child to the parent's task list and put `Part of #<parent>` in the child body.
- **Record a blocker**: use GitHub's native issue dependencies: `gh issue create --blocked-by <n>,<n> ...` or `gh issue edit <child> --add-blocked-by <blocker>` (`gh` 2.94+). If dependencies aren't available, put `Blocked by: #<n>, #<n>` in the ticket body.
- **Check blockers**: `gh api 'repos/{owner}/{repo}/issues/<n>' --jq .issue_dependencies_summary.blocked_by` counts open blockers. A ticket is unblocked when every blocker is closed.
- **Comment**: `gh issue comment <number> --body "..."`.
- **Label**: `gh issue edit <number> --add-label "..."` or `--remove-label "..."`.
- **Close**: post the reason with `gh issue comment`, then run `gh issue close <number>`. This also records the reason if the issue is already closed.

**PRs as a request surface: no.**

## Wayfinding

- **Map**: one issue labelled `wayfinder:map`, with Notes, Decisions-so-far, and Fog sections.
- **Child ticket**: link it to the map and apply `wayfinder:<type>` (`research`, `prototype`, `grilling`, or `task`).
- **Frontier**: take the first open child in map order with no open blockers and no assignee.
- **Claim**: run `gh issue edit <n> --add-assignee @me` before making other changes.
- **Resolve**: comment with the result, close the child issue, and add a short summary and link to the map's Decisions-so-far.
