# Git History

## Repository Policy

- Local Git is used for rollback, review, and bug investigation.
- Secret files, credentials, real novels, and private source attachments are intentionally ignored.
- Remote pushes use the explicitly authorized private GitHub repository.

## Quick Commands

- Status: git status --short
- Recent history: git log --oneline --decorate -n 20
- Inspect a commit: git show <hash>
- Restore a file from a commit: git restore --source <hash> -- <path>

## Change Log

| Date | Commit message | Type | Files | Validation | Notes |
| --- | --- | --- | --- | --- | --- |
| 2026-09-30 | chore: initialize repository history | init | .gitignore, GIT_HISTORY.md | Not run: baseline snapshot | Created secret-safe local history for the rebuild. |
