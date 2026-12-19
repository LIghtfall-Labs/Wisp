# `image`

Shows a picture. Lowers to `<img>`.

```
@image "logo.png", alt: "Wisp logo", width: 120
```

| Argument | Type | Meaning |
|---|---|---|
| positional | `string` | the image URL or file path |
| `alt` | `string` | text for screen readers, and shown if the image fails to load |

Plus the [base properties](README.md#base-properties). No children.

Events: `click`, `hover`, `key`.
