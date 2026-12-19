# `textarea`

A multi-line text box. Lowers to `<textarea>`. It works like
[input](input.md), except it has no `submit` event (Enter adds a new line).

```
@textarea bind: source, height: 300
  key "ctrl+s"
    save()
```

| Argument | Type | Meaning |
|---|---|---|
| `bind` | reactive `string` `var` | two-way binding |
| `value` | `string` | one-way value. Pair it with `change` to write back |
| `placeholder` | `string` | grey hint shown while empty |
| `rows` | `int` | visible lines of text, when no `height` is given |

Plus the [base properties](README.md#base-properties). No children.

Events: `change v` (the new text), `click`, `hover`, `key`.

## Rebuilding after typing stops

```
@textarea bind: source
  change v
    cancel(pending)
    pending = after(300, () => rebuild())
```
