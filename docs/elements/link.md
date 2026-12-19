# `link`

A hyperlink. Lowers to `<a>`.

```
@link "Wisp on GitHub", href: "https://github.com/"
```

| Argument | Type | Meaning |
|---|---|---|
| positional | `string` | the link text |
| `href` | `string` | where the link goes |

Plus the [base properties](README.md#base-properties). No children.

Events: `click`, `hover`, `key`.
