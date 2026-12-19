# TODO

## Next

- [x] Implement Wisp Core (spec v0.5 Core). The README lists the few parts not built.
- [ ] Reveal a hidden widget's inspector once spec section 12 settles the syntax (`wisp run --show-hidden`).
- [ ] Check `extern` values against their declared types in development builds (spec section 10.4).
- [ ] `--release`: shorten names, not just trim whitespace.
- [ ] VS Code TextMate grammar for `.wsp` (planned in the earlier spec drafts).
- [ ] `wisp run`: rebuild on file change instead of on page refresh.
- [ ] `wisp fmt`: reflow code, not just indentation and whitespace.
- [ ] Pre-render the first state of reactive parts as HTML instead of building it in script.
- [ ] Install clippy and clean up its warnings.
- [ ] Measure and report the real runtime size (minified and gzipped).

## Known limits

- [ ] The runtime core grew by about 600 bytes for `key`, `after` and `ext`. It is included whole whenever a page has state. Split it if size matters.
- [ ] "A `key` clause on the root widget" (spec section 5.2) is read as a clause on a widget at the top of the root's view; event clauses directly in a widget body are a compile error.

- [ ] Narrowing works on names only: `if m[k] != null` does not narrow `m[k]`; read it into a `let` first.
- [ ] A raw object pushed into a reactive list is not `===` to the proxy read back, so `contains` is false (see `codegen/mod.rs`).
- [ ] `theme.x` works only directly as a property value, not inside expressions.
- [ ] Function calls take positional arguments only.
- [ ] `bind` supports only `string`.

## Later (from the spec)

- [ ] Standard library and package manager (still open in spec section 12).
- [ ] Browser playground.
- [ ] Widget inheritance is a non-goal in Core (spec section 1.2); classes keep `extends`.
- [ ] Local themes that add their own tokens.
- [ ] `bind` for numeric types.
- [ ] `bigint`.
- [ ] More events and layout elements.

## Testing

- [ ] More browser tests: `hover`, `stack` layout, nested `for` loops, theme switching.
- [ ] Run the browser tests in CI.
