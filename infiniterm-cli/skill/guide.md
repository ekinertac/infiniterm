# Driving infiniterm with ift

infiniterm shows terminals, editors, diffs and browser pages as cards on an infinite canvas, split into workspaces. When `$INFINITERM_CARD_ID` is set, you are running in one of its terminal cards. `ift` talks to the running app, so you can see and drive the other cards from your shell.

`ift --help` lists every verb and its flags: read it first. This guide covers only what the help does not say. Exit code 1 means infiniterm is not running.

## Your own card

- `$INFINITERM_CARD_ID` is your card's id. `ift ls` into a pipe prints one tab-separated row per card: id, group, directory, state, remote, number. Your number is the sixth column of the row whose first column is your id.
- Name other cards by number (`7` or `#7`, stable across restarts) when you talk to the user, and by id in scripts.
- Never type into, close or move your own card.

## Typing into another card

- `ift read <card>` before you type, and again afterwards to see the result.
- To a shell: `ift send 7 "make test" --enter`.
- To a coding agent (Claude Code, Codex and others): send the text, then Enter in a separate call. The agent receives text plus `--enter` as one paste, so the Enter turns into a newline in its prompt.

  ```
  ift send 7 "run the tests and report"
  ift send 7 --key enter
  ```

- Never send `ctrl-d`. A shell that exits closes its card, and it has ended cards whose agent had already quit. Stop an agent with `ctrl-c` or its own exit command. `ift card reopen` brings back the last closed card.
- To wait for an agent, poll `ift ls --agents`: `working` means busy, and `waiting`, `done` or `failed` mean its turn is over. Then `ift read` it, and `ift clear-state <card>` once you have handled it.

## Opening files

- Use `ift -n <file>[:line]` (a card of its own) or `ift -t <file>` (a tab). Never bare `ift <file>`: inside a card it opens over your own card and blocks until the user closes it, like `vim`.
- `ift diff` is the way to show the user your changes.

## Leave the user's view and cards alone

- `ift focus` and `ift terminal` move what the user is looking at. Use them when the user asked, or when you are handing them something.
- Close, move or protect only cards you opened, unless the user asks.
- Clean up when the task is done: close every card you opened only to do the work (a scratch terminal, a file you opened to check something), and `ift clear-state` every card you drove once you have read its answer. The state colour of an agent you asked something stays on its card until someone clears it. Leave open only what you opened for the user to look at, and say which cards those are.
- `ift run <command-id>` acts on whichever card has the focus, which may not be the one you mean. Prefer a dedicated verb when one exists.

## Ask the user before these

They change the user's setup, restart things or reach other machines:

- bare `ift` (launches the app or brings it to the front) and `ift attach` (interactive: agents must not run it)
- `ift run` commands that quit, restart or close more than one card, such as `app.update.install` and `workspace.close`
- `ift connect`, `ift join`, `ift serve`
- `ift phone add`: its QR code holds a private ssh key, so never copy that output anywhere. Also `ift phone remove`, `ift push add`, `ift push remove`
- `ift install`, `ift install-skill` and every `install-*-hooks` verb, which write into the user's dotfiles
- `ift licence`, `ift update-key`, `ift update-sign`

## Scratch instances

`INFINITERM_DATA_DIR=<dir>` points `ift` at another instance, for example one started for a test. Never start a second copy of the app without it.
