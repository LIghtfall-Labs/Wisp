# `stack`

Layers its children on top of each other. Lowers to a `<div>` laid out as a
CSS grid.

```
@stack width: 200, height: 120
  @image "bg.png"
  @text "title", x: 12, y: 8
  @button "close", right: 8, y: 8
```

`stack` has no arguments of its own. Use the base `alignment` (default
`top_left`) to place children that are not positioned. See the
[base properties](README.md#base-properties). Takes children.

## Positioned and non-positioned children

- A child with `x`, `y`, `right` or `bottom` is **positioned**: it sits that
  many pixels from the stack's left, top, right or bottom edge, and does not
  affect the stack's size.
- A child with none of these is **non-positioned**: it is placed by the
  stack's `alignment`, and the stack grows to fit the largest one.
- Later children draw over earlier ones.
- `x` and `right` together with no `width` stretch the child across.
- Using `x`, `y`, `right` or `bottom` on a child of anything other than a
  `stack` is a compile error.

Events: `click`, `hover`, `key`.
