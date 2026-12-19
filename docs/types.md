# Wisp types

This page lists every type a Wisp variable, parameter or return value can have.
It follows section 3 of `Wisp-Language-Spec.md`. The type checker that enforces
it is `wispc/src/types.rs`.

## 1. Declarations

| Form | Meaning |
|---|---|
| `var name: T = value` | a variable. Directly inside a widget body it is reactive: changing it updates the page |
| `let name: T = value` | a name bound once; it cannot be reassigned and is never reactive |
| `const name: T = value` | a constant; its value must be known at compile time |

The type can be left out when it can be inferred: `var n = 0` is `int`.
Function parameters and return types must always be written.

## 2. Primitives

| Type | Meaning | Literals |
|---|---|---|
| `int` | whole number (a JavaScript number, exact up to 2^53) | `42`, `1_000`, `0xff`, `0b1010` |
| `float` | decimal number | `4.2`, `1e3` |
| `string` | text, as UTF-16 code units | `"hi"`, `'hi'`, `"n is $n"`, `"${a + b}"`, `"\u{1F600}"` |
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
| `result<T,E>` | a success `ok(value)` or a failure `err(error)` | `fn parse(s: string) -> result<int, string>` |
| a class name | an instance of a `class` you declare | `var t: Todo = Todo("milk")` |
| an enum name | one case of an `enum` you declare, possibly carrying data | `var s: Shape = Circle(1.0)` |
| `Widget.Name` | a class or enum declared inside another widget's body | `let t: Lexer.Token = Lexer.Token.Eof` |
| `Problem` | a built-in class: one compiler diagnostic, as `wisp_build` and `wisp_fmt` report it. Fields: `file`, `line`, `col`, `len`, `msg`, `note` (`string` or `int`) | `fn(string, list<Problem>)` |

Map literals use names as keys, so they are always `map<string, V>`. Where a
class is expected, a map literal builds that class: `let p: Point = {x: 1, y: 2}`.

Enum values are compared by value: `Shape.Rect(1.0, 2.0) == Shape.Rect(1.0, 2.0)`
is `true`. Lists, maps and class instances compare by identity.

Lists, maps and class instances held in a reactive `var` are wrapped in a deep
proxy, so `xs.push(4)` or `t.done = true` updates the page.

## 4. Alignment values

Some element properties take an alignment instead of a value of the types above.
They are written as bare names and are only valid as that property's value.

| Kind | Values |
|---|---|
| alignment | `top_left`, `top`, `top_right`, `left`, `center`, `right`, `bottom_left`, `bottom`, `bottom_right` |
| main axis | `start`, `center`, `end`, `space_between`, `space_around`, `space_evenly` |
| cross axis | `start`, `center`, `end`, `stretch` |
| direction (`scroll`) | `vertical`, `horizontal`, `both` |

## 5. Built-in members

| Type | Members |
|---|---|
| `string` | `length`, `s[i]`, `code(i)`, `slice(a, b?)`, `index_of(t)`, `starts_with(t)`, `ends_with(t)`, `contains(t)`, `split(sep)`, `upper()`, `lower()`, `trim()`, `replace(a, b)` |
| `list<T>` | `length`, `xs[i]`, `push`, `pop()` (gives `T?`), `insert`, `remove_at`, `clear`, `slice(a, b?)`, `contains`, `index_of`, `join(sep)` on `list<string>` |
| `map<K,V>` | `length`, `m[k]` (gives `V?`), `has`, `remove`, `keys()`, `values()` |
| `result<T,E>` | `is_ok()`, `is_err()`; unpack with `match` or `try` |
| any value | `to_string()` |

Static helpers: `int.parse(s)` and `float.parse(s)` give a `result`, and
`string.from_code(n)` gives a one-unit string.

An out-of-range `xs[i]` or `s[i]` stops the program with its `line:col` in a
development build. `--release` drops that check.

## 6. Conversions and checks

- `/` and `**` always give a `float`: `3 / 2` is `1.5`.
- `%` on two `int`s gives an `int`.
- `int(x)` truncates toward zero: `int(-3 / 2)` is `-1`. `float(x)` converts to `float`.
- `int("42")` and `float("4.2")` also convert strings. Invalid text gives `0`;
  use `int.parse` to find out.
- `&`, `|`, `^`, `<<` and `>>` take and give `int`, working on the low 32 bits.
- `a..b` is the `list<int>` from `a` up to, not including, `b`. In `for i in a..b`
  no list is built.
- Assigning a `float` to an `int` without `int(...)` is a compile error.
- `x is T` tests a type at runtime. `T` is `int`, `float`, `string`, `bool`,
  `color`, a class name or `null`. `x is Shape.Dot` tests an enum case.

## 7. Not supported

- User-defined generics. Only `list<T>`, `map<K,V>` and `result<T,E>` take type arguments.
- A 64-bit `bigint` (deferred).

## 8. Gotcha

`list<int>=` lexes as `>=`, so put a space before `=`: `var xs: list<int> = []`.
