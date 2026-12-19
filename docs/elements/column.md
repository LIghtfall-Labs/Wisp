# `column`

Lays its children out top to bottom. Lowers to a vertical flex `<div>`.

```
@column padding: 24, spacing: 8, cross_align: center
  @text "Title"
  @button "OK"
```

| Argument | Type | Meaning |
|---|---|---|
| `spacing` | `int` | gap between children in pixels |
| `main_align` | `start`, `center`, `end`, `space_between`, `space_around`, `space_evenly` | vertical placement |
| `cross_align` | `start`, `center`, `end`, `stretch` | horizontal placement |

Plus the [base properties](README.md#base-properties). Takes children.
A child with `flex: n` takes a share of the leftover height.

Events: `click`, `hover`, `key`.

See also [row](row.md), [scroll](scroll.md).
