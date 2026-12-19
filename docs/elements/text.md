# `text`

Shows a line of text. Lowers to `<span>`.

```
@text "hello"
@text "hello, $name", size: 20, bold: true, color: gray
```

| Argument | Type | Meaning |
|---|---|---|
| positional | `string` | the text. `$name` and `${expr}` interpolate and stay live |
| `size` | `int` | font size in pixels |
| `bold` | `bool` | bold text |

Plus the [base properties](README.md#base-properties). No children.

Events: `click`, `hover`, `key`.

`text` is not editable. For text the user can change, use [input](input.md)
or [textarea](textarea.md) with `bind:`.
