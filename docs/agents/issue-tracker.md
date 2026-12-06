# GitHub issue tracker

Issues and specs live in GitHub Issues for `linuxperf/sys-analyzer`. Use the `gh` CLI. On issue and PR commands, pass `--repo linuxperf/sys-analyzer` to target this repository.

## Issues

- **Publish an issue or spec.** Run `gh issue create --title "..." --body "..."`. For a multiline body, use `--body-file` with a file or `--body-file -` with standard input.
- **Fetch a ticket.** Run `gh issue view <number> --json number,title,body,labels,comments`.
- **List tickets.** Run `gh issue list --state open --json number,title,body,labels,comments`. Use `--label`, `--state`, and `--limit` to cover the requested scope.
- **Comment.** Run `gh issue comment <number> --body "..."`.
- **Apply or remove labels.** Use `gh issue edit <number> --add-label "..."` or `--remove-label "..."`. For triage roles, use the mapping in `docs/agents/triage-labels.md`.
- **Close.** Post the explanation with `gh issue comment <number> --body "..."`, then run `gh issue close <number>`. This also records the explanation when the issue is already closed.

## Parents and blockers

Use native GitHub sub-issues and issue dependencies. A ticket is unblocked when every blocker is closed.

| Operation | GitHub CLI 2.94 or newer |
| --- | --- |
| Create a child issue | `gh issue create --parent <parent> ...` |
| Attach an existing child | `gh issue edit <parent> --add-sub-issue <child>` |
| Create a blocked issue | `gh issue create --blocked-by <n>,<n> ...` |
| Add a blocker to an existing issue | `gh issue edit <child> --add-blocked-by <blocker>` |

For older GitHub CLI versions, use the REST API through `gh api`.

- **Attach a child.** Run `gh api --method POST repos/linuxperf/sys-analyzer/issues/<parent>/sub_issues -F sub_issue_id=<child-id>`.
- **Add a blocker.** Run `gh api --method POST repos/linuxperf/sys-analyzer/issues/<child>/dependencies/blocked_by -F issue_id=<blocker-id>`.
- **Find the database ID.** Run `gh api repos/linuxperf/sys-analyzer/issues/<number> --jq .id`.
- **Count open blockers.** Run `gh api repos/linuxperf/sys-analyzer/issues/<number> --jq .issue_dependencies_summary.blocked_by`. You can also run `gh issue view <number> --json blockedBy --jq '[.blockedBy.nodes[] | select(.state == "OPEN")] | length'`.

Where native sub-issues are unavailable, put `Part of #<parent>` at the top of the child body and link the child in the parent's task list. Where native dependencies are unavailable, put `Blocked by: #<n>, #<n>` at the top of the child body.

## Pull requests as a triage surface

**PRs as a request surface: no.** Set this to `yes` if external pull requests should enter the triage queue.

When enabled, apply the same labels and states to issues and PRs.

- **Read a PR.** Use `gh pr view <number> --json number,title,body,labels,comments` and `gh pr diff <number>`.
- **List external PRs.** Run `gh api --paginate 'repos/linuxperf/sys-analyzer/pulls?state=open' --jq '.[] | select(.author_association | IN("OWNER","MEMBER","COLLABORATOR") | not) | {number, title, author: .user.login, author_association, labels: [.labels[].name]}'`.
- **Comment, label, or close.** Use `gh pr comment`, `gh pr edit --add-label` or `--remove-label`, and `gh pr close`.

GitHub issues and PRs share a number space. When the surface is unclear, try `gh pr view <number>`, then `gh issue view <number>`.

## Wayfinding

- **Map.** Use a single issue labeled `wayfinder:map` with Notes, Decisions-so-far, and Fog sections.
- **Child ticket.** Link each ticket to the map as a sub-issue and apply the corresponding `wayfinder:research`, `wayfinder:prototype`, `wayfinder:grilling`, or `wayfinder:task` label. Use the parent and blocker conventions above.
- **Find the next ticket.** List the map's children with `gh api --paginate repos/linuxperf/sys-analyzer/issues/<map>/sub_issues` or read its fallback task list. Choose the first open child in map order with zero open blockers and zero assignees.
- **Claim.** Make `gh issue edit <number> --add-assignee @me` the session's first write.
- **Resolve.** Post the answer and close the ticket. In the map's Decisions-so-far, add a short summary and a link to the answer.
