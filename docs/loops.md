# Wisp loops

Wisp has two loops for ordinary code, `for` and `while`, and one for the view,
a view `for` that draws one widget per item. This page covers all three. It
follows sections 6.1 and 6.3 of `Wisp-Language-Spec.md`.

## 1. `for` in code

A `for` inside a function, event clause or other code runs its block once per
item and draws nothing:

```
fn left() -> int
  let n = 0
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

Anything else is a compile error: ``cannot loop over a `int` ``.

The loop variable is read-only, and it exists only inside the loop's block.

## 2. `while`

`while` repeats its block as long as the condition is `true`. The condition
must be a `bool`.

```
let i = 0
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
- For `list<int>` and `list<string>`, rows are matched by value when the values
  are unique, and by position otherwise.
- To choose the key yourself, add `key:`:

```
for todo in todos, key: todo.id
  @text todo.title
```

Two items with the same key in one list is a runtime error in development
builds.

## 4. Not supported

- `break` and `continue`. Use a `while` with a condition, or `return` from a
  function.
- Number ranges such as `for i in 0..10`. Use a `while` with a counter.
- `while` in the view. Only `for` can draw widgets.
- `if` in the view. Use `show` and `hide`.

## 5. Examples

- [examples/todos/app.wsp](../examples/todos/app.wsp) uses both kinds of `for`:
  one draws the todo rows, and one counts unfinished todos in `left()`.
