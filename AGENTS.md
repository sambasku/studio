# AGENTS.md (sambasku/studio)

Rules for every agent that works on this repository (Claude Code reads it through `CLAUDE.md`). SambasKu Studio is the macOS app, in Rust and GPUI, that manages the episodes of [sambasku/content](https://github.com/sambasku/content). The user is called **Tuan**; talk to them in relaxed Indonesian ("kamu").

## Language
- Code, comments, commit messages and everything in the app: English. `README.md`: Indonesian.
- No em dash or en dash anywhere, only `-`.
- Every text the app shows lives in `locales/en.json` and is read with `tr`, `fill` or `count`. Never write one in the code. `cargo test` finds unused and missing keys.
- The content itself (scripts, captions, requirements) stays Indonesian and belongs to the other repository.

## Look
- Dark only, no blue, neutral greys, SambasKu yellow as the accent. Other colours only for stages and results.
- Compact and clean: labels as short as possible, the explanation in a tooltip.
- Line icons for tabs, headings and steps. No shadows or embossing.
- Every action has a small animation (`src/ui/motion.rs`). Things that move for a long time share one slow ticker, because a render needs the processor.
- Horizontal logo + "Studio" in the sidebar, portrait logo where a portrait one fits.

## Safety
- The content repository is Tuan's work and is public. Try things on a copy (`SAMBASKU_ROOT`, `SAMBASKU_SETTINGS`), never on the real folder.
- Files are copied in, never moved or overwritten; removing one means the Trash.
- Git: fast-forward or rebase only, never force, commit only what was chosen.
- What the agent did is kept in the settings folder, never in a repository.
- Tests never start the real agent.

## Work
- Branch `main`: one finished piece of work is one commit, then push.
- Before a commit: `cargo test`, `cargo clippy --all-targets`, and look at the changed page in the running app.
- A changed page gets a new screenshot in `docs/`.
