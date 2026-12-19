# Wisp types

This page lists every type a Wisp variable, parameter or return value can have.
It follows section 5 of `Wisp-Language-Spec.md`. The type checker that enforces
it is `wispc/src/types.rs`.

## 1. Declarations

| Form | Meaning |
|---|---|
| `var name: T = value` | a variable. Directly inside a widget body it is reactive: changing it updates the page |
| `let name: T = value` | a variable that is never reactive |
| `const name: T = value` | a constant |

The type can be left out when it can be inferred: `var n = 0` is `int`.
Function parameters and return types must always be written.

## 2. Primitives

| Type | Meaning | Literals |
|---|---|---|
| `int` | whole number (a JavaScript number, exact up to 2^53) | `42` |
| `float` | decimal number | `4.2`, `1e3` |
| `string` | text | `"hi"`, `'hi'`, `"n is $n"`, `"${a + b}"` |
| `bool` | true or false | `true`, `false` |
| `color` | a color | `#f80`, `#ff8800`, `#ff8800cc`, or a named color such as `red`, `navy`, `transparent` |
| `void` | no value; only as a function's return type | none |

## 3. Composite types

| Type | Meaning | Example |
|---|---|---|
| `list<T>` | a growable list of `T` | `var xs: list<int> = [1, 2, 3]` |
| `map<K,V>` | keys of `K` to values of `V`. `K` must be `int` or `string` | `var m = { a: 1, b: 2 }` is `map<string,int>` |
| `T?` | `T` or `null`. Only a nullable type accepts `null` | `var name: string? = null` |
| `widget` | a widget value, such as a child passed into another widget | a parameter `child: widget` |
| `fn(A, B) -> R` | a function taking `A` and `B` and returning `R` | `fn load(done: fn(string) -> void)` |
| a class name | an instance of a `class` you declare | `var t: Todo = Todo("milk")` |
| `Problem` | a built-in class: one compiler diagnostic, as `wisp_build` and `wisp_fmt` report it. Fields: `file`, `line`, `col`, `len`, `msg`, `note` (`string` or `int`) | `fn(string, list<Problem>)` |

Map literals use names as keys, so they are always `map<string, V>`.

Lists, maps and class instances held in a reactive `var` are wrapped in a deep
proxy, so `xs.push(4)` or `t.done = true` updates the page.

## 4. Alignment values

Some element properties take an alignment instead of a value of the types above.
They are written as bare names and are only valid as that property's value.

| Kind | Values |
|---|---|
| alignment | `top_left`, `top_center`, `top_right`, `center_left`, `center`, `center_right`, `bottom_left`, `bottom_center`, `bottom_right` |
| main axis | `start`, `center`, `end`, `space_between`, `space_around`, `space_evenly` |
| cross axis | `start`, `center`, `end`, `stretch` |

## 5. Built-in members

| Type | Members |
|---|---|
| `string` | `length`, `upper()`, `lower()`, `trim()`, `contains(s)`, `replace(a, b)` |
| `list<T>` | `length`, `push`, `pop`, `insert`, `remove_at`, `clear`, `contains`, `index_of`, `xs[i]` |
| `map<K,V>` | `length`, `has`, `remove`, `keys()`, `values()`, `m[k]` |

## 6. Conversions and checks

- `/` and `**` always give a `float`: `3 / 2` is `1.5`.
- `%` on two `int`s gives an `int`.
- `int(x)` truncates toward zero: `int(-3 / 2)` is `-1`. `float(x)` converts to `float`.
- `int("42")` and `float("4.2")` also convert strings. Invalid text gives `0`.
- Assigning a `float` to an `int` without `int(...)` is a compile error.
- `x is T` tests a type at runtime. `T` is `int`, `float`, `string`, `bool`,
  `color`, a class name or `null`.

## 7. Not supported

- User-defined generics. Only `list<T>` and `map<K,V>` take type arguments.
- A 64-bit `bigint` (deferred).

## 8. Gotcha

`list<int>=` lexes as `>=`, so put a space before `=`: `var xs: list<int> = []`.
