# Wisp lists

`list<T>` is Wisp's growable list: an ordered sequence of values that all have
type `T`. It is one of the two generic types (the other is `map<K,V>`).

## 1. Making a list

```
var nums: list<int> = [1, 2, 3]
var names = ["ada", "alan"]          // inferred: list<string>
var empty: list<string> = []         // an empty list needs a type
var todos: list<Todo> = []           // a list of class instances
var grid: list<list<int>> = [[1, 2], [3, 4]]
```

Write a space before `=`: `list<int>=` lexes as `>=`.

## 2. Reading and writing items

```
let first = nums[0]       // indexes start at 0
nums[1] = 20              // replace an item
let n = nums.length       // number of items
```

The index must be an `int`. Reading past the end is not checked by the
compiler.

## 3. Methods

| Method | Returns | What it does |
|---|---|---|
| `length` | `int` | the number of items (a property, no `()`) |
| `push(x)` | `void` | adds `x` at the end |
| `pop()` | `T?` | removes and returns the last item, or `null` if the list is empty |
| `insert(i, x)` | `void` | inserts `x` at index `i`, shifting later items |
| `remove_at(i)` | `T?` | removes and returns the item at `i`, or `null` if there is none |
| `clear()` | `void` | removes every item |
| `contains(x)` | `bool` | whether `x` is in the list |
| `index_of(x)` | `int` | the index of the first `x`, or `-1` if it is not there |

`pop` and `remove_at` return a nullable `T?`, so check for `null` before using
the result as a `T`.

### Examples

Each line starts from `var xs: list<int> = [1, 2, 3]`.

```
xs.length              // 3

xs.push(4)             // xs is [1, 2, 3, 4]

let last = xs.pop()    // last is 3, xs is [1, 2]
if last != null
  print last           // a `T?` must be checked before it is used as a `T`

xs.insert(0, 9)        // xs is [9, 1, 2, 3]

let gone = xs.remove_at(1)   // gone is 2, xs is [1, 3]

xs.clear()             // xs is []

xs.contains(2)         // true
xs.contains(42)        // false

xs.index_of(3)         // 2
xs.index_of(42)        // -1

xs.slice(1, 3)         // [2, 3], a new list; xs is unchanged
xs.slice(1)            // [2, 3]

["a", "b"].join("-")   // "a-b"; only on list<string>

xs[5]                  // out of range: stops with its line:col (development builds)
```

`0..5` is the list `[0, 1, 2, 3, 4]`.

## 4. Looping

In code, a `for` visits each item:

```
var total = 0
for n in nums
  total += n
```

In a view, a `for` draws one widget per item:

```
for t in todos
  @text t.title
```

See [loops.md](loops.md) for how rows are matched to items.

## 5. Lists and the page

A list held in a reactive `var` (one declared directly in a widget body)
updates the page by itself. `push`, `pop`, `insert`, `remove_at`, `clear`,
`xs[i] = x`, and changes to an item's fields (`t.done = true`) all redraw
whatever reads the list.

```
widget Counter
  var n: int = 0
  var history: list<int> = []

  @column
    @button "++"
      click
        history.push(n)
        n += 1
    @text "presses: ${history.length}"
```

## 6. Known issue

A raw object pushed into a reactive list is not `===` to the item read back,
so `contains` can return `false` for it (see [TODO.md](../TODO.md)).

## 7. Examples

- [examples/counter/counter.wsp](../examples/counter/counter.wsp): a `list<int>` history.
- [examples/todos/app.wsp](../examples/todos/app.wsp): a list of class instances, drawn with a view `for` and edited with `push` and `remove_at`.
