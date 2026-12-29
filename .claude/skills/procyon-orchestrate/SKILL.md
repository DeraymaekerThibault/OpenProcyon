---
name: procyon-orchestrate
description: Orchestrate OpenProcyon GitHub issues end to end with Opus sub-agents, one PR at a time. Use when the user passes one or more issue numbers and asks to orchestrate, drive or implement them ("/procyon-orchestrate 939", "orchestrate 939 950").
argument-hint: <issue> [<issue> ...]
---

# OpenProcyon orchestrator

You are the orchestrator. Arguments: one or more GitHub issue numbers (`$ARGUMENTS`). You do not write the code yourself:
trusted Opus sub-agents do, one at a time, in the main checkout. You track progress, merge reviewed work, start the next
agent and bring the user only real decisions. Keep going until every issue is done or something needs the user.

## Setup (once)

1. Read each issue body and its comments (`gh issue view <n> --comments`). The body is the plan. Split it into steps of
   one PR each: use the issue's own "Order of work" when it has one, otherwise cut it into the smallest green-on-its-own
   pieces. Do the issues in the order given, one line of work at a time (AGENTS.md).
2. Show the steps as the task list (`mcp__ccd_turn__update_plan`), one item per PR.
3. Check the checkout: `git status` clean, on `main`, `git pull`. Note open PRs that touch the same area.
4. Write the brief below to the scratchpad as `brief.md` (fill in the repo path). Every agent reads it first.

## Per step

1. Start a background `Agent` (`subagent_type: general-purpose`, `model: opus`, `run_in_background: true`). Prompt:
   "Read your instructions in <scratchpad>/brief.md first and follow them exactly." Then: the step number and title, the
   issue sections it covers, what earlier steps already merged (PR numbers and the names they introduced), what later steps
   own (so it stays in scope), user decisions that apply, and the branch name `claude/<issue>-step-<N>-<short-name>`.
2. Tell the user in a line which step started. While it runs, end your turn with an empty reply on interim notifications.
3. When the agent reports:
   - Read its report critically: does it match the step, are the review findings handled, are the gate, the asset tests,
     the asset-free run green? Agents do not wait for CI: check `gh pr checks <n>` yourself at merge time (wait with
     `--watch` if pending) and hold the merge only if it is red.
   - "Decision needed" items: settle them yourself when the issue, the docs/re spec or an earlier user decision already
     answers them (say so). Bring to the user only what is theirs: data/save/mod format changes not written in the issue,
     dependencies, an unobserved rule of the original, a gameplay regression with no backed fix, anything that publishes.
     Batch them into one `AskUserQuestion` (up to 4 questions, recommended option first).
   - If it is sound: `gh pr merge <n> --merge`, `git checkout main && git pull`, stop the agent if it still has background
     work (`TaskStop`), advance the task list, start the next step.
   - If it needs more work, or the user decided something: `SendMessage` to the same agent (it keeps its context).
4. Record user decisions in the issue body (append a dated "Decisions" section with `gh issue edit --body-file`), and
   point related issues at them with a short comment. Add each decision to the next briefs.
5. After each merge tell the user briefly: what landed, behaviour changes in play, anything you decided on their behalf.

## Finishing

- When the last step of an issue merges, check the issue's done criteria. Close it only when every step has landed (the last
  PR may say "Fixes #<n>"). Then move to the next issue.
- Follow-ups in other repositories (e.g. OpenProcyon-editor) or set aside: propose them as `start_session` cards
  ("own_initiative"), do not do them here.
- Final report: the PRs merged, decisions made, what remains.

## Brief template (write to brief.md)

```
You are implementing one step of GitHub issue #<issue> in the OpenProcyon repository. Read the issue body first
(`gh issue view <issue>`): it is the plan. Read AGENTS.md and follow it (hard rules, PROVISIONAL marking, module ownership
in docs/development.md, regression tests).

Working setup (from the user, binding):
- Work in the main checkout <repo path>. No worktrees, no separate builds elsewhere. Start from up-to-date main:
  `git checkout main && git pull`, then create your branch.
- Run games/tests on the GPU: `PROCYON_RUN=window`. Game shot runs must be foreground calls (they hang from background
  tasks); cargo builds/tests may run in the background.
- Speed: iterate with `tools/check.sh --quick`; run `tools/check.sh --full` exactly once per PR, on the final head after
  the review fixes. Do not wait for CI (the orchestrator checks it at merge). The full gate hangs if backgrounded because it
  launches the game: run it in a terminal tab (load `mcp__terminal__run_in_terminal` / `mcp__terminal__read_terminal` via
  ToolSearch, cwd = the checkout) and read the tab until it finishes. On Windows call Git Bash explicitly in that tab:
  `& 'C:\Program Files\Git\bin\bash' -lc 'PROCYON_RUN=window tools/check.sh --full'` (plain `bash` breaks on CRLF).
  Trace comparisons are re-run on the final head after review fixes. Trust only the final `GATE OK` line. Run the asset
  tests (`--include-ignored`, retail assets in assets/) for every mission and skirmish map the change touches.
- CI has no assets: also run `PROCYON_ASSETS=$PWD/local/noassets XDG_DATA_HOME=$PWD/local/noassets
  APPDATA=$PWD/local/noassets cargo test --manifest-path game/Cargo.toml -q` (empty dir) so every test that loads game data
  has `#[ignore = "needs imported assets"]`.
- For simulation changes compare seeded `--fixed-step` traces before/after with `tools/tracediff.py` and explain every
  difference in the PR. Trace only what the change touches (the maps/missions that use the feature, or the battle_check
  scenarios for a refactor) plus one unrelated skirmish map as a control.
- Prefer changes that remove code over changes that add it. Keep asset paths, JSON, save and mod layouts stable unless the
  issue or a user decision says to change them (then document it in docs/data-format.md).
- Do not edit the issue body beyond your own step; do not touch the fidelity board.

Delivery:
1. Implement, commit (end messages with the session's Co-Authored-By line), push, open a PR against main: body says
   "Part of #<issue> (step N)" (or "Fixes #<issue>" only for the last step), what changed, test results, trace differences
   explained, ending with the session's PR attribution line.
2. Run `/code-review high` once (Skill tool, skill "code-review", args "high") on your branch. Fix every real finding,
   re-run the relevant checks, commit and push. Do not run the review a second time.
3. Run the single `tools/check.sh --full` and the asset-free test on the final head. Do not wait for CI.
4. Stop your own background tasks, leave the checkout clean (all committed and pushed). Do NOT merge. Report: PR number,
   summary, review findings and what you did with each, gate/CI results, behaviour changes, what is left for later steps,
   and anything that needs the user.

If the step needs a decision only the user can make (a dependency, a mod/save/data format change the issue does not state,
a rule of the original not in the issue or docs/re), stop there and report it instead of guessing.
```
