# How arch3d is built

arch3d's code is written by a swarm of AI models, not by hand. Local open-weight models running on
consumer and workstation hardware do most of the work; cloud models take the pieces they get stuck
on. People set the plan, run the swarm and review the results. The swarm's own scripts live outside
this repository; this page describes what you can see of it here.

## Roles

- **Lead.** Plans each phase as small segments and writes the phase's acceptance checks before any
  code. The checks are in [`tests/acceptance/phase-N`](../../tests/acceptance).
- **Implementers.** Work the segments in parallel, each on its own branch. When one segment blocks
  the rest, idle implementers race it at different sampling temperatures.
- **Integrator.** Merges one change at a time, and only after it builds, its own tests and the tests
  of every crate that depends on it pass, and the whole workspace test suite has passed again on top
  of the latest `arch3d` head.
- **Test writers.** Two more seats write extra tests for work that has already merged.
- **Escalation.** A stuck segment goes to a stronger model, then to a human operator, then back to
  the lead to be planned again.

## What the history looks like

| Commit subject | What it is |
|---|---|
| `<segment>: round N (<machine>)` | One round of work on a segment, by the model seat on that machine |
| `Merge <segment>: ...` | The integrator's merge of a finished segment |
| `harden-<segment>: round N` | A later hardening pass on work that already merged |
| `upstream-sync-<commit>: merge upstream upstream/main up to <commit>` | CADCraft's `main` merged in |
| `upstream-sync-<commit>: README below the marker from upstream <commit>` | CADCraft's README refreshed below the marker |

The machine names in commit subjects are the swarm's own hosts.

## Keeping in step with CADCraft

CADCraft's `main` is merged into `arch3d` regularly. Each sync is a branch named
`upstream-sync-<commit>` that goes through the same gates as any other change, so a sync that breaks
an arch3d test is fixed before it merges. Everything in [README.md](../../README.md) below the
`<!-- arch3d: ... -->` marker is CADCraft's README at that commit and is replaced on each sync; edit
only the part above the marker.

To see the last sync:

```sh
git log --oneline --grep upstream-sync -1
```

## The phases

The [design log](DESIGN.md) has one section per phase: what was planned, what landed, and the gaps
that were left. [docs/arch3d/README.md](README.md) maps each part of the program to its crate.

## Live status

While the swarm is running, its dashboard is published to the `dashboard` branch every 15 minutes:
[STATUS.md](https://github.com/andydhamm/cadcraft-arch3d/blob/dashboard/STATUS.md).
