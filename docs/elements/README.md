# Wisp elements

Built-in elements are shown with `@`, like user widgets: `@text "hi"`. Nothing
appears on screen unless it is invoked. This folder has one page per element.
It follows section 4.7 of `Wisp-Language-Spec.md`; the element table the
compiler uses is `wispc/src/elements.rs`.

| Element | HTML | Positional | Children | Page |
|---|---|---|---|---|
| `text` | `<span>` | `value: string` | no | [text.md](text.md) |
| `button` | `<button>` | `label: string` | no | [button.md](button.md) |
| `input` | `<input>` | none | no | [input.md](input.md) |
| `textarea` | `<textarea>` | none | no | [textarea.md](textarea.md) |
| `image` | `<img>` | `src: string` | no | [image.md](image.md) |
| `link` | `<a>` | `label: string` | no | [link.md](link.md) |
| `frame` | `<iframe>` | none | no | [frame.md](frame.md) |
| `column` | `<div>`, vertical flex | none | yes | [column.md](column.md) |
| `row` | `<div>`, horizontal flex | none | yes | [row.md](row.md) |
| `scroll` | `<div>`, vertical flex that scrolls | none | yes | [scroll.md](scroll.md) |
| `stack` | `<div>`, layered children | none | yes | [stack.md](stack.md) |

A user widget draws the children it is given with `@children`; see
[children.md](children.md).

## Arguments

Positional arguments come first, then named ones (`name: value`), separated by
commas. An indented block under the element holds its children (if it takes
any) and its event clauses.

```
@column padding: 16, spacing: 8
  @text "Title", size: 24, bold: true
  @button "OK"
    click
      done()
```

## Base properties

Every element, and every user widget, accepts these:

| Property | Type | Meaning |
|---|---|---|
| `id` | name | names the element for the `styles` block |
| `width`, `height` | `int` | size in pixels |
| `color` | `color` | text color |
| `bg` | `color` | background color |
| `padding` | `int` or `list<int>` | inner space |
| `margin` | `int` or `list<int>` | outer space |
| `alignment` | alignment | where the content sits |
| `flex` | `int` | share of free space in a `row` or `column` parent |
| `radius` | `int` | corner radius |
| `opacity` | `float` | `0.0` to `1.0` |
| `x`, `y`, `right`, `bottom` | `int` | position inside a `stack` only (see [stack.md](stack.md)) |

`padding` and `margin` take one number for all sides, two (`[vertical,
horizontal]`) or four (`[top, right, bottom, left]`).

## Events

| Event | Works on | Parameter |
|---|---|---|
| `click` | every element | none |
| `hover` | every element | optional `bool`, `true` on enter |
| `key "ctrl+s"` | every element, while focus is inside it | none; the browser's default action for that combination is prevented |
| `key k` | every element, while focus is inside it | the combination as a `string`, such as `"shift+tab"` |
| `change` | `input`, `textarea` | the new `string` |
| `submit` | `input` (Enter pressed) | none |
| `message` | `frame` | the `string` the page sent |

A combination lists its modifiers first, in the order `ctrl`, `alt`, `shift`,
`meta` (Cmd on a Mac): `"ctrl+s"`, `"shift+meta+z"`, `"escape"`. A `key` clause
on a widget at the top of the root widget's view listens on the whole page.

Timers that an event clause starts with `after` are cancelled when its widget is
removed from the page.

An event clause that isn't valid for the element is a compile error.
