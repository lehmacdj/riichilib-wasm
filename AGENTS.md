# Agent Instructions

This project uses **bd** (beads) for issue tracking. Run `bd onboard` to get started.

## Quick Reference

```bash
bd ready              # Find available work
bd show <id>          # View issue details
bd update <id> --status in_progress  # Claim work
bd close <id>         # Complete work
```

## Landing the Plane (Session Completion)

**When ending a work session**, you MUST complete ALL steps below.

**MANDATORY WORKFLOW:**

1. **File issues for remaining work** - Create issues for anything that needs follow-up
2. **Run quality gates** (if code changed) - Tests, linters, builds
3. **Commit changes** (if code changes) - use `jj ci` describing the change
3. **Update issue status** - Close finished work, update in-progress items
4. **Clean up** - Clear stashed changes / temporary changes
5. **Commit changes** - All changes committed
6. **Hand off** - Provide context for next session
