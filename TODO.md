# TODO

## Next

- [ ] Implement Wisp Core (spec v0.5 Core). The README lists what is missing.
- [ ] VS Code TextMate grammar for `.wsp` (planned in the earlier spec drafts).
- [ ] `wisp run`: rebuild on file change instead of on page refresh.
- [ ] `wisp fmt`: reflow code, not just indentation and whitespace.
- [ ] Pre-render the first state of reactive parts as HTML instead of building it in script.
- [ ] Install clippy and clean up its warnings.
- [ ] Measure and report the real runtime size (minified and gzipped).

## Known limits

- [ ] A line ending in `>` continues onto the next line, so `fn f() -> map<string,string>` swallows the function body. The layout pass cannot tell a closing type bracket from greater-than.

- [ ] The runtime core grew by about 600 bytes for `key`, `after` and `ext`. It is included whole whenever a page has state. Split it if size matters.
- [ ] `key` clauses listen on their widget, so a page-wide shortcut fires only while focus is inside it.

- [ ] A missing map key reads as `undefined` but is typed `V`, not `V?` (see the `shortcut:` comment in `types.rs`).
- [ ] A raw object pushed into a reactive list is not `===` to the proxy read back, so `contains` is false (see `codegen/mod.rs`).
- [ ] `theme.x` works only directly as a property value, not inside expressions.
- [ ] Function calls take positional arguments only.
- [ ] Dotted `@` targets are not supported.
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
