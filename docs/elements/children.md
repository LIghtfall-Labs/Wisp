# `@children`

Not an element: the slot where a user widget draws the children it was given.

```
widget Card
  @column padding: 16, bg: #f4f4f8, radius: 8
    @children
```

Used as:

```
@Card
  @text "inside the card"
  @button "OK"
```

The indented lines under `@Card` are drawn where `Card` writes `@children`.
`children` is not a keyword; it is recognised only as an `@` target.

See [examples/layout/panel.wsp](../../examples/layout/panel.wsp).
