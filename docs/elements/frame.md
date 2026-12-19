# `frame`

Shows a whole HTML document in its own frame, given as a string (`html`, which
lowers to `<iframe srcdoc>`) or by address (`src`).

```
@frame html: page, width: 400, height: 300
  message m
    print m
```

| Argument | Type | Meaning |
|---|---|---|
| `html` | `string` | the document to show |
| `src` | `string` | the address of a page to show instead. Give `html` or `src`, not both |
| `sandbox` | `bool` | `true` by default. Write it as `true` or `false`, not an expression |

Plus the [base properties](README.md#base-properties). No children.

Events: `message m` (a string the inner page sent with `parent.postMessage`), `click`, `hover`, `key`.

## Sandbox

By default the frame is sandboxed: scripts inside it run, but they cannot
reach the page that holds it. `sandbox: false` removes the sandbox.
