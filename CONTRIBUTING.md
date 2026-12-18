# Contributing to Wisp

Thanks for helping. Wisp is small on purpose, so changes that keep it small are
the easiest to accept.

## Getting started

1. Install Rust (stable).
2. `cd wispc && cargo test`. Everything should pass. The browser tests need Edge
   or Chrome and are skipped without one (set `WISP_BROWSER` to point at a binary).
3. Try it: `cargo run -- new demo && cargo run -- run demo/app.wsp`.

## Making a change

- Read [AGENT.md](AGENT.md) for the code layout and rules. They apply to people too.
- Write the tests first: a lexer or parser unit test, a `tests/errors/` case for a
  new error, a `tests/golden/` program for new output, or a `tests/e2e/` case for
  browser behaviour.
- Keep one change per pull request, and explain the why in the description.
- If output changes on purpose, run `WISP_BLESS=1 cargo test` and review the
  snapshot diff before committing it.
- If you change the language, update [Wisp-Language-Spec.md](Wisp-Language-Spec.md)
  and [docs/grammar.md](docs/grammar.md) in the same pull request.

## Ground rules

- No new dependencies in the compiler.
- Files use LF line endings and two-space indentation in `.wsp` code.
- Error messages say what is wrong and, where possible, how to fix it.
- Be kind in reviews and discussions.

## Ideas

[TODO.md](TODO.md) lists what is missing. Open an issue before starting anything
large.

By contributing you agree that your work is released under the repository's
[LICENSE](LICENSE).
