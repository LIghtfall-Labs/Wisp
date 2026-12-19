# `row`

Lays its children out left to right. Lowers to a horizontal flex `<div>`.

```
@row spacing: 8, main_align: space_between
  @text t.title
  @button "x"
```

| Argument | Type | Meaning |
|---|---|---|
| `spacing` | `int` | gap between children in pixels |
| `main_align` | `start`, `center`, `end`, `space_between`, `space_around`, `space_evenly` | horizontal placement |
| `cross_align` | `start`, `center`, `end`, `stretch` | vertical placement |

Plus the [base properties](README.md#base-properties). Takes children.
A child with `flex: n` takes a share of the leftover width.

Events: `click`, `hover`, `key`.

See also [column](column.md).
