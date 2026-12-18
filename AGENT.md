# Agent guide

Instructions for AI coding agents working on Wisp. Humans may find them useful too.

## What this repo is

Wisp is a small, statically typed UI language that compiles to one HTML file. The
spec is [Wisp-Language-Spec.md](Wisp-Language-Spec.md). The compiler is the Rust
crate in [wispc/](wispc/), with no dependencies beyond the standard library. The
parser's grammar is in [docs/grammar.md](docs/grammar.md).

## Commands

Run from `wispc/`:

```
cargo build
cargo test                    # unit, golden and browser tests
WISP_BLESS=1 cargo test       # rewrite snapshots after an intended output change
cargo run -- check path/to/app.wsp
```

Windows: cargo lives in `~/.cargo/bin`; add it to `PATH` if the shell can't find it.

## Layout

Phases run in this order, and each lives in its own file under `wispc/src/`:

`lexer.rs` → `parser.rs` → `module.rs` → `resolve.rs` → `types.rs` → `reactive.rs` → `codegen/`

- Do not mix phases. The parser builds the AST and resolves nothing. The AST is
  never mutated; later passes write to side tables keyed by node id.
- `runtime/*.js` is embedded with `include_str!` and ships inside generated pages.
  Keep it small. Do not put comments there that you would not want in every page.

## Rules

- **Test first.** A new syntax construct or feature gets tests for valid input,
  edge cases and expected errors before the implementation.
- **Every error needs a span.** Diagnostics render the source line and a caret.
  Add a `tests/errors/<name>.wsp` for each new error message.
- **Guard recursion.** Anything that recurses on user input needs a depth limit.
- **Document grammar ambiguities** in `docs/grammar.md` section 6 when you resolve one.
- **Keep output minimal.** A program without state must emit no `<script>`. Runtime
  parts are included only when the program uses them. Tests check this.
- **Standard library only.** Do not add a dependency to the compiler.
- **LF line endings.** `.gitattributes` enforces this. CRLF in `runtime/*.js` leaks
  into every generated page and breaks the golden snapshots.
- A known limit gets a `shortcut: <limit>, <when to upgrade>` comment.

## Changing the language

The spec is the source of truth. If an implementation choice narrows or departs
from it, record that in the "Where this implementation narrows or interprets the
spec" list in [README.md](README.md).
