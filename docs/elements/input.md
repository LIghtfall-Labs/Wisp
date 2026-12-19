# `input`

A one-line text box. Lowers to `<input>`.

```
@input bind: name, placeholder: "your name"
  submit
    add()
```

| Argument | Type | Meaning |
|---|---|---|
| `bind` | reactive `string` `var` | two-way: typing writes the variable, and changing the variable updates the box |
| `value` | `string` | one-way: shows the value. Pair it with `change` to write back |
| `placeholder` | `string` | grey hint shown while empty |

Plus the [base properties](README.md#base-properties). No children.

Events: `change v` (the new text), `submit` (Enter pressed), `click`, `hover`, `key`.

## `bind` or `value`

```
@input bind: name            // two-way

@input value: name           // one-way plus event
  change v
    name = v
```

- `bind` accepts only a reactive `var` of type `string`.
- `bind` and `value` together is a compile error.
- A `change` clause may be added alongside `bind`. It runs after the variable is written.
