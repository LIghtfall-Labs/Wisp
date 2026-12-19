# `scroll`

A [column](column.md) whose content scrolls when it is larger than the box.
Lowers to a vertical flex `<div>` that scrolls.

```
@scroll height: 300, spacing: 4
  for line in lines
    @text line
```

| Argument | Type | Meaning |
|---|---|---|
| `spacing` | `int` | gap between children in pixels |
| `main_align` | `start`, `center`, `end`, `space_between`, `space_around`, `space_evenly` | vertical placement |
| `cross_align` | `start`, `center`, `end`, `stretch` | horizontal placement |

Plus the [base properties](README.md#base-properties). Takes children.

Give it a `height` (or `flex` inside a column) so it has a size to scroll
within; without one it grows to fit and never scrolls.

Events: `click`, `hover`, `key`.
