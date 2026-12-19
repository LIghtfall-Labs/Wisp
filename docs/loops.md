# Wisp loops

Wisp has two loops for ordinary code, `for` and `while`, and one for the view,
a view `for` that draws one widget per item. This page covers all three. It
follows sections 6.1 and 6.3 of `Wisp-Language-Spec.md`.

## 1. `for` in code

A `for` inside a function, event clause or other code runs its block once per
item and draws nothing:

```
fn left() -> int
  var n = 0
  for t in items
    if not t.done
      n += 1
  return n
```

What it can loop over:

| Value | The loop variable is |
|---|---|
| `list<T>` | each item, a `T` |
| `map<K,V>` | each key, a `K`. Read the value with `m[k]` |
| `string` | each character, a `string` |
| `a..b` | each `int` from `a` up to, not including, `b` |

Anything else is a compile error: ``cannot loop over a `int` ``.

The loop variable is read-only, and it exists only inside the loop's block.

`for i in 0..10` counts without building a list. Outside a `for`, `a..b` is a
`list<int>`.

`break` leaves the innermost loop and `continue` skips to its next round. Both
are compile errors outside a `while` or `for`:

```
for i in 0..100
  if i % 2 == 0
    continue
  if i > 9
    break
  print i
```

## 2. `while`

`while` repeats its block as long as the condition is `true`. The condition
must be a `bool`.

```
var i = 0
while i < 5
  print i
  i += 1
```

## 3. `for` in the view

A `for` in a widget's view draws its block once per item:

```
for t in items
  @row spacing: 8
    @text t.title
    @button "x"
      click
        items.remove_at(items.index_of(t))
```

If `items` is a reactive `var`, the rows update by themselves when the list
changes: `push` adds a row, `remove_at` removes one.

### Matching rows to items

When the list changes, Wisp keeps each row attached to its own item:

- For lists of objects and class instances, each item is its own key. Removing
  an item from the middle removes just that row, and the other rows keep their
  state, such as typed text and focus.
- Enum values are matched by value, so a list of `Shape.Dot` and `Shape.Circle(1.0)`
  keeps its rows when it is rebuilt.
- For `list<int>` and `list<string>`, rows are matched by value when the values
  are unique, and by position otherwise. To keep rows stable for repeated plain
  values, wrap each in a class.

A view `for` takes no `key:` argument: Core removed it.

## 4. Not supported

- `while` in the view. Only `for` can draw widgets.
- `if` in the view. Use `show` and `hide`.

## 5. Examples

- [examples/todos/app.wsp](../examples/todos/app.wsp) uses both kinds of `for`:
  one draws the todo rows, and one counts unfinished todos in `left()`.
