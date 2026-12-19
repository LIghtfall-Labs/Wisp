# Wisp

A small, statically typed language for web UIs. One `.wsp` file is one widget, and
the compiler turns a program into a single `.html` file. Parts that never change
become plain HTML with no JavaScript. Reactive parts get a runtime of a few KB
that updates only the DOM nodes that read the changed state.

## Run it

You need [Rust](https://rustup.rs). From the repo root:

```
.\run.cmd                 # Windows: the showcase example on port 8080
.\run.cmd counter 3000    # pick an example and a port
```

Then open the address it prints and press Ctrl+C to stop. `run.cmd` builds the
compiler on first use and does not need `cargo` or `wisp` on your PATH.

On other systems, or to use `wisp` directly:

```
cd wispc && cargo build --release
./target/release/wisp run ../examples/showcase/app.wsp --port 8080
```

Examples are in [examples/](examples). Other commands: `wisp build`, `check`,
`test`, `fmt`, `new`.

The language is described in [Wisp-Language-Spec.md](Wisp-Language-Spec.md). The
grammar the parser implements is in [docs/grammar.md](docs/grammar.md), and every
type is listed in [docs/types.md](docs/types.md), and loops are covered in
[docs/loops.md](docs/loops.md) and lists in [docs/lists.md](docs/lists.md). Each built-in element has a page in
[docs/elements/](docs/elements/README.md).

```
widget Counter(start: int = 0)
  var n: int = start

  @column spacing: 8
    @text "count: $n", size: 20
    @button "++"
      click
        n += 1
    show n > 9
      @text "double digits", color: orange
```

## Build and use

The compiler is `wispc`, a Rust crate with no dependencies outside the standard
library. Its binary is `wisp`.

```
cd wispc
cargo build --release
./target/release/wisp new hello          # starter project
./target/release/wisp run hello/app.wsp  # http://127.0.0.1:8080, rebuilds on refresh
```

| Command | What it does |
|---|---|
| `wisp build app.wsp [-o dir] [--pwa] [--release]` | writes `dir/index.html` (default `dist/`) and copies `extern` files. `--pwa` adds a manifest and an offline service worker from the `app` block. `--release` drops runtime checks and minifies |
| `wisp build main.wsp --target script [-o dir]` | writes `dir/main.js`, one file that runs on Node, Deno and Bun |
| `wisp run app.wsp [--port n]` | serves the app and the files next to it on localhost; each page load rebuilds |
| `wisp run main.wsp --target script [--runtime r] [-- args]` | builds the script and runs it on Node, Deno or Bun (the first found, or `r`); exits with `main`'s return value |
| `wisp check app.wsp [--json] [--target script]` | type-checks only. `--json` prints `{"ok", "errors": [{file, line, col, len, code, message, fix}]}` |
| `wisp test [path]` | runs every `test` block in the `.wsp` files under `path` (default `.`), each in a fresh script, and reports failed `assert`s with `line:col`. Needs Node, Deno or Bun |
| `wisp fmt [path] [--check]` | re-indents the file, or every `.wsp` file under `path`, to 2 spaces per block and trims trailing spaces |
| `wisp new name` | creates `name/app.wsp` |

Examples are in [examples/](examples/): `hello`, `counter` (lists, `show`/`else`, imports, styles), `todos` (classes, `for`, `bind`), `themes` (runtime theme switch), `shapes` (inheritance), `layout` (maps, `@children`, `stack`), `wordcount` (a command-line script with a hidden
widget, an enum, `match`, `result`, `extern` and a test; spec section 11.3). `examples/counter` is the two-file
program from an earlier draft of the spec's app example (section 11.2).

## The compiler in the browser

`wispc-wasm/` wraps the compiler for `wasm32-unknown-unknown` with plain `extern "C"` functions (standard library only).
`wisp_build` and `wisp_fmt` load it as `wispc.wasm` next to the page:

```
cd wispc-wasm
cargo build --release
cp target/wasm32-unknown-unknown/release/wispc_wasm.wasm path/to/app/wispc.wasm
```

## Tests

```
cd wispc
cargo test
```

- Unit tests for the lexer (indentation edge cases), the parser, the formatter
  and CSS lowering.
- `tests/golden/`: whole programs with snapshots of the generated HTML, or of the
  expected error.
- `tests/errors/`: one file per diagnostic, with its rendered message.
- `tests/e2e/`: programs run in headless Edge or Chrome. Scripted clicks and typing
  run, and the resulting DOM is compared with a snapshot. The test is skipped if no
  Chromium-based browser is installed. Set `WISP_BROWSER` to point at one (as root
  on Linux, point it at a script that adds `--no-sandbox`).
- `tests/script.rs` and `tests/script/`: `--target script` programs and `wisp test`,
  run on the first of Node, Deno and Bun found (or `WISP_RUNTIME`). Skipped when none
  is installed.

After an intended output change, run `WISP_BLESS=1 cargo test` to rewrite the
snapshots, then review the diff.

## How the compiler works

`lexer` (with the INDENT/DEDENT layout pass) → `parser` → `module` (imports,
cycles, load order) → `resolve` (one widget per file, ids, `styles` rules) →
`types` (scopes and types) → `reactive` (compile-time values) → `codegen` (HTML,
CSS, JS).

- **Static first.** The root widget is rendered at compile time. Each part that
  depends on state becomes a `<template>` placeholder that the script fills on
  load. Widgets whose whole view is known at compile time are inlined as HTML and
  emit no JavaScript.
- **Reactivity.** A `var` is a signal. Reads in the view subscribe the exact text
  node, attribute or style they feed. Lists, maps and class instances held in a
  `var` are wrapped in a deep proxy, so `items.push(x)`, `user.name = "Sam"` and
  changes made through aliases all update the page.
- **Tree shaking.** Only widgets and helpers the script reaches are emitted. The
  proxy is emitted only when a program has a reactive list, map or object, and the
  list runtime only when it has a view `for`.

## Wisp Core

The spec describes **Wisp Core** (spec v0.5 Core), and the compiler implements it:
directory imports with `as` prefixes and same-directory widgets, the `@Root` line,
`hidden widget`, `enum` and `match`, `result<T,E>` with `ok`, `err` and `try`,
`break`/`continue`, bit operators, ranges, `0x`/`0b`/`_` literals and `\u{...}`,
the Core string and list methods, `int.parse`/`float.parse`/`string.from_code`,
`test`/`assert`/`wisp test`, `--target script`, `wisp check --json` and
`--release`. Browser services, the frame `message` event and `string.replace` came
from v0.6 and are kept (spec sections 9.4, 5.2 and 3.4).

Not built yet:

- Revealing a hidden widget's inspector (spec section 12 leaves the syntax open).
- `comptime`, `macro` and `quote` are reserved words only; the spec says the Rust
  compiler never implements them (section 9.3).
- Development builds do not check `extern` values at runtime (section 10.4 lists
  this as a development check).

## Where this implementation narrows or interprets the spec

- **Ids become classes.** `id: box` lowers to `class="box_2f9a"`, not
  `id="box"`. A widget used twice would otherwise put the same HTML id on the page
  twice. Rules from the `styles` block apply the same way.
- **Reactive parts are built by the script** at their placeholders. Their first
  render is not pre-rendered as HTML.
- **Theme tokens** can only be used directly as a property value (`bg: theme.primary`),
  not inside larger expressions. Tokens must be colors or numbers.
- **`**` always gives a `float`**, like `/`.
- **Maps** have `int` or `string` keys. Map literals use names as keys, so they
  are `map<string, V>`.
- **Built-in methods** are the ones in spec sections 3.4 and 3.5, plus `to_string()`
  on any value. The full list is in [docs/types.md](docs/types.md).
- **Function calls take positional arguments only.** Named arguments are for `@`
  invocations. Enum cases with data are built positionally too: `Rect(2.0, 3.0)`.
- **Same-directory widgets are found by name.** A file loads a sibling file only if
  it names that sibling's widget, so unrelated files in the folder are not compiled.
  Two files in one folder declaring the same widget is an error only when that
  name is used.
- **The root widget is only the root.** When a root line names a widget, that
  widget cannot also be used with `@` inside the page.
- **`try` unwinds with a JavaScript exception** that the enclosing function catches
  and returns as its `err`. It is invisible to Wisp code.
- **`--target script` output is an ES module** when an `extern` file imports
  something (such as `node:fs`). Node runs it as `main.js` from version 22.7; on
  older Node, rename it to `main.mjs`.
- **`--release` minifies by trimming indentation and blank lines.** Names are not
  shortened.
- **`wisp check --json` codes** (`W` and four hex digits) are a hash of the message
  with its quoted names taken out, so a code stays the same for the same kind of
  error.
- **Base properties on a user widget**, such as `@Card padding: 8`, wrap it in a
  `div`. If only `color` or event clauses are given, the wrapper is
  `display: contents` and does not affect layout.
- **`int("42")` and `float("4.2")`** also convert strings. Invalid text gives `0`.
- **`wisp run`** rebuilds when the page is requested, rather than watching files.
- **`wisp fmt`** only fixes indentation and whitespace. It does not reflow code.
- **`frame` is sandboxed by default** (`sandbox="allow-scripts"`). `sandbox: false` turns it off, and the value must be a literal.
- **`key` on the root widget** listens on the whole page for clauses on the
  widgets at the top of the root's view; everywhere else a `key` clause listens on
  its widget, while focus is inside it.
- **Extern functions and widgets are trusted.** Their declared types are not checked at runtime.
- **Pages with `extern` use `<script type="module">`**, so they must be served, not opened from `file://`.
