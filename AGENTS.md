# AGENTS.md (sambasku/studio)

Rules for every agent that works on this repository (Claude Code reads it through `CLAUDE.md`). SambasKu Studio is the desktop app, in Rust and GPUI, that manages the episodes of [sambasku/content](https://github.com/sambasku/content). macOS comes first; Windows and Linux have to keep working. The user is called **Tuan**; talk to them in relaxed Indonesian ("kamu").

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

## Three systems
- What differs between the systems is in `src/system.rs` (folders, programs, processes), `pasteboard.rs`, `media.rs`, `ui/video.rs` and `ui/video_mac.rs`. Other files ask `system::MAC` or `system::WINDOWS` at most.
- Start programs with `system::program`, find them with `system::find`, write shortcuts with `secondary-`, compare paths as `Path`, never as text with `/`.
- Without a Windows or Linux computer, the "Build" workflow is the check: tests and lint on every pull request. A push to `main` is not tested, so changes go through a pull request. Window pictures in the `look-*` artifacts appear only on a `vX.Y.Z` tag. Look at the test results after changing anything above.
- A build of our own is "SambasKu Studio Dev" with its own name, icon and folders; `STUDIO_RELEASE=1` makes the one people download. Never let the two share a folder or an app id. `src/update.rs` finds the files of a release by the names `packaging/package.sh` gives them and what is inside them, so change both together. A release is a tag, and only Tuan decides on one.

## Problems
- A failure the user sees goes through `fail(text, trace, cx)`, which logs it and offers Send report; an ordinary notice through `tell`. The rest goes to `log`.
- A report never leaves by itself: it opens a mail, and `report::clean` hides tokens, addresses and private folder names first.

## Safety
- The content repository is Tuan's work and is public. Try things on a copy (`SAMBASKU_ROOT`, `SAMBASKU_SETTINGS`), never on the real folder.
- Files are copied in, never moved or overwritten; removing one means the Trash.
- Git: fast-forward or rebase only, never force, commit only what was chosen.
- What the agent did is kept in the settings folder, never in a repository.
- Tests never start the real agent.

## Work
- Every new feature gets a branch of its own from an up-to-date `main`, named after what it does, and enters through a pull request. Nothing is pushed to `main` directly, and a merged branch is not used again. Tuan decides when to merge.
- One finished piece of work is one commit.
- Before a commit: `cargo test`, `cargo clippy --all-targets`, and look at the changed page in the running app.
- A changed page gets a new screenshot in `docs/`.
