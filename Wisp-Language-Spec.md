# Wisp language spec v0.5 (Core)

2026-12-19 · Christian Alexander James Diaz

## 1. Overview

Wisp is a small, statically typed, widget-centric language. A Wisp app compiles to HTML, CSS and a tiny JavaScript runtime; a Wisp script compiles to one JavaScript file that runs on Node, Deno or Bun. Source files use `.wsp`, the compiler is `wispc`, and the command-line tool is `wisp`.

This spec defines **Wisp Core**: the V1 UI language plus the few additions needed to write real tools in Wisp, the Wisp compiler first among them. It replaces spec v0.4 and settles all 15 of its open interpretations.

### 1.1 Design principles

- **Simple first.** Wisp is a solo project meant to stay easy to learn. Every feature takes its smallest useful form, and anything that can wait does.
- **One file, one widget.** Each file declares exactly one widget. Everything else in the file is attached to it.
- **Nothing shows unless invoked with `@`.** Built-in elements and user widgets alike.
- **Short, bracket-free code.** Indentation blocks, no semicolons, no braces around blocks, no parentheses around conditions.
- **Pay only for what you use.** Static parts compile to plain HTML with no JavaScript; hidden parts of the UI cost nothing; runtime pieces are emitted only when a program needs them.
- **No dependencies.** Users install nothing beyond `wisp`; the Rust compiler uses only Rust’s standard library.
- **Errors point at the code.** Every error carries `line:col` and a source excerpt.

### 1.2 Non-goals

- Native or LLVM targets. The JavaScript engine is the JIT.
- User-defined generics. Only `list<T>`, `map<K,V>`, `result<T,E>` and `T?` are generic.
- A virtual DOM, exceptions, inheritance of widgets, and browsers without `Proxy`.
- `await`. Asynchronous work uses callbacks.

### 1.3 What is new in v0.5

| Area | v0.5 |
|---|---|
| Imports | A directory is imported, not a file: `import "./ui"` |
| App root | The entry widget is the root automatically; `@App` overrides it |
| Logic files | `hidden widget` holds logic and renders nothing |
| Data types | `enum` with data, `match`, built-in `result<T,E>`, bit operators |
| Loops | `break` and `continue`; view `for` has no `key:` argument |
| Strings | Character access, slicing and code points |
| Interop | `extern` blocks bind JavaScript functions and widgets |
| Targets | `--target script` for Node, Deno and Bun; `--pwa` for installable apps |
| Elements and events | `textarea`, `frame`, `scroll`; the `key` event; timers |
| Testing | `test` blocks, `assert`, and `wisp test` |
| Browser services | `save`, `load`, file download and pick, and the compiler in the page (kept from v0.6) |
| Later | `comptime` and hygienic macros, reserved now and shipped after self-hosting |

## 2. Lexical rules

- Indentation uses spaces only. A tab is an error.
- A block opens with an indented line after a block keyword. There is no trailing `:` and there are no braces.
- Blank lines and comment-only lines are ignored for indentation.
- Inside `()`, `[]` and `{}`, newlines and indentation are ignored.
- A newline ends a statement, except when the line ends in a binary operator or `,`, or the next line starts with `.`.
- Dedenting to a level that was never opened is an error.
- Comments: `// line` and `/* block */`.
- Strings: `"..."` or `'...'`. Interpolation: `"count: $n"` for a name, `"${a + b}"` for an expression. Escapes: `\n`, `\t`, `\\`, `\"`, `\'`, `\$`, `\u{1F600}`.
- Numbers: `42`, `3.14`, `1e9`, `0xff`, `0b1010`, and `_` as a digit separator (`1_000_000`). A bare number used as a size means pixels.
- Colors: `#rgb`, `#rrggbb`, `#rrggbbaa`, and named colors (`red`, `white`, `orange` and so on), which are predeclared constants of type `color`.
- Element, property and event names are lowercase snake_case (`main_align`). User widgets, classes and enums are capitalized by convention (`Counter`).

### 2.1 Keywords

```
widget hidden show hide else for in if while break continue return
match enum class extends super this static get set construct
var let const fn true false null is and or not
import as extern print theme styles test assert try
```

Reserved for later: `comptime`, `macro`, `quote`.

**Contextual words.** Event names (`click`, `hover`, `change`, `submit`, `key`, `message`) are keywords only as the first word of a clause line inside an invocation block. `app` is a keyword only at the top level of the entry file. Anywhere else they are ordinary names, so a map can still have a field called `key`.

### 2.2 Operators

```
+  -  *  /  %  **              math
&  |  ^  <<  >>               bits (int only)
..                            range (for loops)
<  <=  >  >=  ==  !=  is  in   relational
and  or  not                    logic
=  +=  -=  *=  /=  %=           assignment
++  --                          statements only
?  :  =>  ->  .  ,  (  )  [  ]  {  }
@                               invokes a widget
```

Precedence, lowest to highest: ternary `? :`, `or`, `and`, relational, `|`, `^`, `&`, `<<` `>>`, `+` `-`, `*` `/` `%`, `**` (right-associative), unary `not` `-`, then calls, `.` and `[]`.

## 3. Types, values and functions

### 3.1 Primitive types

| Type | Meaning |
|---|---|
| `int` | whole number, a JavaScript number exact up to 2^53 |
| `float` | decimal number |
| `string` | text |
| `bool` | `true` or `false` |
| `color` | a color value |
| `void` | no value, function returns only |

### 3.2 Composite types

```
list<T>   map<K,V>   result<T,E>   T?   widget   fn(A, B) -> R
```

- `T?` is nullable, and only a nullable type accepts `null`.
- Classes and enums declared in a file are types too.
- A declaration may omit its type when it can be inferred: `var n = 0` is an `int`. Function signatures are always annotated.
- Bare names such as `center` or `space_between` are accepted where the expected type is an alignment, because the checker knows the expected type from the property.

### 3.3 Numbers and conversion

- `/` always produces a `float`: `3 / 2` is `1.5`.
- `int(x)` truncates toward zero; `float(x)` converts to `float`. Assigning a `float` to an `int` without `int(...)` is a compile error.
- `%` on two `int`s gives an `int`.
- **Bit operators** `&`, `|`, `^`, `<<` and `>>` take and return `int`. They work on the low 32 bits, as in JavaScript, so `x & 0xff` and hash mixing behave the same on every runtime. The 2^53 limit for ordinary `int` math is unchanged.

### 3.4 Strings

A string is a sequence of UTF-16 code units, as in JavaScript. There is no separate character type: a character is a string of length 1.

| Operation | Result |
|---|---|
| `s.length` | `int` number of code units |
| `s[i]` | `string` of length 1; out of range is a runtime error |
| `s.code(i)` | `int` code unit at `i` |
| `string.from_code(n)` | `string` of length 1 |
| `s.slice(a, b)` | substring from `a` up to `b`; `b` may be left out |
| `s.index_of(t)` | `int`, or `-1` when not found |
| `s.starts_with(t)`, `s.ends_with(t)`, `s.contains(t)` | `bool` |
| `s.split(sep)` | `list<string>` |
| `s.trim()`, `s.lower()`, `s.upper()` | `string` |
| `s.replace(a, b)` | `string` with every `a` replaced by `b`; a `$` in `b` is literal |
| `int.parse(s)`, `float.parse(s)` | `result<int, string>`, `result<float, string>` |
| `"$x"` or `x.to_string()` | any value as text |

To build a long string, push parts onto a `list<string>` and call `parts.join("")`. This is fast on every JavaScript engine, so Core has no separate builder type.

### 3.5 Lists and maps

| `list<T>` | `map<K,V>` |
|---|---|
| `xs.length`, `xs[i]`, `xs[i] = v` | `m.length`, `m[k]` (gives `V?`), `m[k] = v` |
| `xs.push(v)`, `xs.pop()` (gives `T?`) | `m.has(k)`, `m.remove(k)` |
| `xs.insert(i, v)`, `xs.remove_at(i)` | `m.keys()`, `m.values()` |
| `xs.slice(a, b)`, `xs.index_of(v)`, `xs.contains(v)` | `k in m` |
| `xs.join(sep)` on `list<string>` |  |
| `v in xs` |  |

Keys of a `map` are `string` or `int`. List and map literals are `[1, 2, 3]` and `{name: "Sam", age: 3}`; an object literal assigned to a class type builds that class.

### 3.6 Variables

- `var` declares a mutable variable. Directly inside a widget body it is reactive (section 5).
- `let` declares a variable that cannot be reassigned. Its contents can still change: `let xs = []` then `xs.push(1)` is fine.
- `const` declares a compile-time constant. Its value must be a literal or an expression of other constants.

### 3.7 Functions

```
fn add(a: int, b: int) -> int
  return a + b
```

- Parameters are annotated and may have defaults: `fn greet(name: string = "you")`.
- A function with no `->` returns `void`.
- Function values: `(x: int) => x * 2` is a `fn(int) -> int`. Functions are first-class and close over their surroundings.

### 3.8 Classes

```
class Point
  var x: float
  var y: float
  construct(x: float, y: float)
    this.x = x
    this.y = y
  get length -> float
    return (x ** 2 + y ** 2) ** 0.5
```

Classes have fields, a constructor, methods, getters, setters and `static` members. `extends` and `super` give single inheritance between classes; widgets cannot inherit.

### 3.9 Enums and `match`

An enum is a closed set of cases. A case may carry data.

```
enum Token
  Ident(name: string)
  Num(value: float)
  Newline
  Eof
```

- Build a case with `Token.Ident("x")` or `Token.Eof`. Where the expected type is known, the enum name may be left out: `let t: Token = Eof`.
- Enum values are immutable and compared by value: `Token.Num(1) == Token.Num(1)` is `true`.
- `t is Token.Eof` tests the case without unpacking it.

`match` picks the first arm whose pattern fits, and binds the case’s data by position:

```
match tok
  Ident(n)
    print "name $n"
  Num(v)
    print "number $v"
  Newline, Eof
    print "end of line"
```

- A `match` on an enum must cover every case, or end with an `else` arm. A missing case is a compile error that names it.
- `match` also works on `int` and `string` values with literal arms; these always need an `else`.
- Several patterns may share one arm, separated by commas, when none of them binds data.
- `_` ignores one field: `Bin(op, _, _)`.
- `match` is a statement. To produce a value, assign or `return` inside the arms.

### 3.10 `result<T, E>` and `try`

`result<T, E>` is a built-in enum with two cases, `ok(value: T)` and `err(error: E)`. They are written lowercase and need no enum name:

```
fn parse_port(s: string) -> result<int, string>
  let n = try int.parse(s)
  if n < 1 or n > 65535
    return err("port out of range: $n")
  return ok(n)
```

- `try expr` unwraps an `ok` value, or returns the `err` from the current function at once. It is only allowed in a function that itself returns a `result` with the same error type.
- `r.is_ok()`, `r.is_err()` and `match` with `ok(v)` and `err(e)` arms read a result directly.
- Wisp has no exceptions. A runtime error (an out-of-range index, a failed `assert`) stops the program with a message and `line:col`.

## 4. Files and widgets

### 4.1 File layout

One file is one module and declares exactly one widget. A file holds, in this order:

1. `import` lines, then any `extern` blocks.
2. In the entry file only: an optional `app` block (section 10.3) and an optional `@Root` line (section 4.4).
3. Optional `theme` blocks: global in the entry file, local in any other file (section 7).
4. The widget declaration and its attached helpers: `fn`, `class`, `enum`, `const` and `let` declarations, and top-level `print` statements that run once at startup.
5. Optional `test` blocks (section 9.2).
6. At most one `styles` block, last in the file.

A helper is **attached** to the file’s widget: it is private, ships with the widget and cannot be imported on its own. A file with no widget, or with two, is a compile error.

### 4.2 Widgets are classes

```
widget Counter(start: int = 0)
  var n: int = start
  @button "count: $n"
    click
      n += 1
```

- Parameters are constructor arguments; `var`s are fields; `fn`s are methods; a `static fn` belongs to the widget itself and is called as `Counter.reset_all()`.
- Each `@` invocation creates an instance.
- A widget is a first-class value of type `widget`. It can be stored, passed as a parameter and invoked by name.
- Widgets cannot inherit in Core.

### 4.3 `@` invokes a widget

Nothing appears on screen unless it is invoked with `@`. This holds for built-in elements (`@text`, `@column`) and user widgets (`@Counter`) alike.

- Arguments follow on the same line: positional first, then named (`name: value`), separated by commas.
- An indented block under an invocation holds that widget’s children, event clauses, and `show`, `hide` and `for` blocks.
- A widget that accepts children places them where it writes `@children`.

```
widget Card
  @column padding: 16
    @children
```

### 4.4 The app root

The file passed to `wisp build` is the **entry file**, and its widget is rendered as the app’s root automatically. To start from a different widget, write one root line at the top level of the entry file, after imports:

```
import "./screens"

@Home

widget App
  ...
```

- At most one root line, and only in the entry file.
- The root line takes no arguments and the root widget’s parameters must all have defaults.
- With `--target script`, the entry is `fn main` instead (section 10.2) and a root line is a compile error.

### 4.5 Hidden widgets

Logic with no UI of its own (a lexer, a store, a set of helpers) lives in a **hidden widget**. It keeps the one-file-one-widget rule while rendering nothing.

```
hidden widget Lexer
  var pos: int = 0
  var src: string = ""

  fn reset(text: string)
    src = text
    pos = 0

  fn peek() -> string
    return pos < src.length ? src[pos] : ""
```

- A hidden widget has exactly one instance, created the first time it is used. Its members are reached through its name: `Lexer.reset(text)`, `Lexer.pos`. Members need no `static`.
- It takes no parameters and may contain no view items: no `@` invocations, `show`, `hide` or view `for`. Writing `@Lexer` is a compile error.
- Its `var`s are reactive like any other widget’s, so a hidden widget can be a shared store: a visible widget that reads `Store.items` updates when it changes. Under `--target script` there is no reactivity and they are plain fields.
- Hidden widgets that are imported but never used are left out of the output.
- For debugging, a developer can reveal a hidden widget, which shows an automatic inspector of its `var`s and their live values. The reveal syntax is still open (section 12); the working sketch is `wisp run --show-hidden`.

### 4.6 Base properties

Every visible widget, built-in or user-defined, accepts these named arguments:

| Property | Type | Meaning |
|---|---|---|
| `id` | name | identifier for `styles` rules |
| `x`, `y`, `right`, `bottom` | `int` | offset in pixels; only on a direct child of a `stack` |
| `width`, `height` | `int` | size in pixels |
| `color` | `color` | text color |
| `bg` | `color` | background color |
| `padding`, `margin` | `int` or `list<int>` | one value, `[vertical, horizontal]`, or `[top, right, bottom, left]` |
| `alignment` | alignment | where the content sits |
| `flex` | `int` | share of free space in a `row` or `column` |
| `radius` | `int` | corner radius |
| `opacity` | `float` | 0.0 to 1.0 |

Using `x`, `y`, `right` or `bottom` on a widget whose parent is not a `stack` is a compile error.

### 4.7 Elements

| Element | HTML | Positional | Named | Children |
|---|---|---|---|---|
| `text` | `<span>` | `value: string` | `size: int`, `bold: bool` | no |
| `button` | `<button>` | `label: string` | none | no |
| `input` | `<input>` | none | `value` or `bind: string`, `placeholder: string` | no |
| `textarea` | `<textarea>` | none | `value` or `bind: string`, `placeholder: string`, `rows: int` | no |
| `column` | `<div>`, vertical flex | none | `spacing`, `main_align`, `cross_align` | yes |
| `row` | `<div>`, horizontal flex | none | `spacing`, `main_align`, `cross_align` | yes |
| `stack` | `<div>`, layered | none | `alignment` | yes |
| `scroll` | `<div>`, overflow | none | `direction: vertical`, `horizontal` or `both` (default `vertical`) | yes |
| `image` | `<img>` | `src: string` | `alt: string` | no |
| `link` | `<a>` | `label: string` | `href: string` | no |
| `frame` | `<iframe>` | none | `html: string` or `src: string`, `sandbox: bool` (default `true`) | no |

- **`stack`** layers its children like Flutter’s `Stack`. A child with `x`, `y`, `right` or `bottom` is positioned at that offset and does not affect the stack’s size. Other children are placed by `alignment` (default `top_left`), the stack sizes to the largest of them, and later children draw on top. `x` with `right` and no `width` stretches the child.
- **`scroll`** needs a bounded size (`height`, `width` or `flex`) to scroll.
- **`frame`** with `html:` loads that string as the frame’s document (`srcdoc`). When `html` is reactive, the frame reloads on change. With `sandbox: true` the frame may run scripts but cannot reach its parent page.

**Layout vocabulary**

| Property | Values |
|---|---|
| `spacing` | `int` gap between children |
| `main_align` | `start`, `center`, `end`, `space_between`, `space_around`, `space_evenly` |
| `cross_align` | `start`, `center`, `end`, `stretch` |
| `alignment` | `center`, `top_left`, `top`, `top_right`, `left`, `right`, `bottom_left`, `bottom`, `bottom_right` |

## 5. State, events and timers

### 5.1 Reactivity is automatic

- Every `var` declared directly in a widget body, hidden widgets included, is reactive. `let` and `const` are not.
- Widget parameters are reactive inputs: when a parent’s state changes, children that read it update.
- A read inside the view subscribes that spot to the variable. A write updates only the DOM nodes that read it.

Every change is seen, however it is made:

```
n += 1                  // assignment
user.name = "Sam"       // field assignment
items.push(x)           // built-in mutator
let a = items
a.push(y)               // through an alias
update(items)           // inside a function that mutates its argument
```

**How it compiles.** A reactive primitive compiles to direct setter calls. A reactive `list`, `map` or class instance is wrapped in a small deep proxy; the raw object is never exposed, so every alias shares the proxy. The proxy code is emitted only when a program declares such a variable, and static types tell the compiler which ones need it. Enum values are immutable, so they never need the proxy.

### 5.2 Event clauses

An event clause is a line inside an invocation’s block, followed by an indented body. The checker verifies at compile time that the event exists for that element and that its parameter has the right type.

```
@button "++"
  click
    n += 1
```

| Event | Valid on | Fires | Clause parameter |
|---|---|---|---|
| `click` | every visible widget | it is clicked | none |
| `hover` | every visible widget | the pointer enters or leaves | optional `bool`, `true` on enter |
| `change` | `input`, `textarea` | the value changes | the new `string` |
| `submit` | `input` | Enter is pressed | none |
| `key` | every visible widget | a key is pressed while it, or something inside it, has focus | the key as a `string` |
| `message` | `frame` | the page inside the frame sends a string with `parent.postMessage` | the `string` |

**`key`.** The parameter is the key combination in lowercase, modifiers first in the order `ctrl`, `alt`, `shift`, `meta`: `"ctrl+s"`, `"shift+enter"`, `"a"`, `"escape"`. A string literal after `key` matches one combination only, and the browser’s default action for it is prevented:

```
@column
  key "ctrl+s"
    save()
  key k
    print "pressed $k"
```

A `key` clause on the root widget catches keys anywhere on the page.

### 5.3 Input binding

`input` and `textarea` can be connected to a variable in two ways.

**One-way plus event:**

```
@input value: name
  change v
    name = v
```

**Two-way:** `@input bind: name`

- `bind` accepts only a reactive `string` `var`. Anything else is a compile error.
- Typing updates the variable, and setting the variable updates the box.
- `bind` and `value` on the same element is a compile error.
- A `change` clause may be added beside `bind`; it runs after the variable is written.

### 5.4 Timers

Two built-in functions schedule work:

```
let t = after(300, () => rebuild())   // runs once, 300 ms from now
cancel(t)                              // stops it if it has not run yet
```

- `after(ms: int, f: fn() -> void) -> int` returns a timer id. `cancel(id: int)` does nothing if the timer already ran.
- Timers work on both targets.
- A repeating timer is `after` called again from inside its own function.
- When a widget instance is removed from the screen, timers it started are cancelled automatically.

## 6. Control flow

Wisp separates **logic** (statements in functions, clause bodies and top-level code) from the **view** (the items under a widget body or an invocation). `if`, `while`, `match` and logic `for` are logic and cannot contain `@`. `show`, `hide` and view `for` are view and draw widgets.

### 6.1 Logic statements

```
if n > 10
  print "big"
else if n > 0
  print "small"
else
  print "none"

while pos < src.length
  if src[pos] == "\n"
    break
  pos += 1

for item in items
  if item.done
    continue
  total += item.cost
```

- A logic `for` iterates a `list`, the keys of a `map`, or a range: `for i in 0..n` counts from `0` up to `n - 1`.
- `break` leaves the innermost `while` or `for`; `continue` skips to its next turn. Outside a loop they are compile errors. Labeled breaks are not in Core.
- `return` leaves the current function, with a value when the function has one.
- `match` is described in section 3.9.

### 6.2 Conditional display

- `show cond` followed by a block mounts its children while `cond` is true. It may have an `else` at the same indentation.
- `hide cond` is the same as `show not cond`.
- A hidden subtree is not created at all, so it costs nothing at runtime. A constant condition is pruned at compile time.

### 6.3 View `for`

A view `for` draws one widget per item:

```
for todo in todos
  @Row todo
```

When the list changes, the runtime matches items to the widgets already on screen:

- **Objects and class instances match by identity.** The deep proxy gives every object a stable identity, so removing an item from the middle removes exactly its widget, and every other row keeps its state (typed text, focus, scroll).
- **Numbers, strings and enum values have no identity,** so they match by value when all values in the list are distinct, and by position otherwise.
- There is no `key:` argument. To keep rows stable for repeated plain values, wrap them in a class.

View `for` also accepts ranges: `for i in 0..count`.

## 7. Styling and themes

Style comes from three layers. The nearer one wins: an inline argument beats a `styles` rule, and a `styles` rule beats the theme. For themes, a widget’s local theme beats the global theme.

### 7.1 Inline arguments

```
@text "count: $n", size: 20, color: #333, id: label
```

### 7.2 Ids and the `styles` block

An element gets an id with `id: name` (not `#name`, which would read as a color). One `styles` block at the end of the file holds rules keyed by id:

```
styles
  label
    size: 20
    color: theme.text
  inc
    bg: theme.primary
    radius: 4
```

- Ids are unique within a file; a duplicate is a compile error. A rule for an id that does not exist is a compile error. An id with no rule is fine.
- Rule properties use the same names and types as named arguments and are type-checked the same way.
- Ids are file-local. The compiler renames them on output (`box` becomes something like `box_2f9a`), so two files can both use `box`.
- The block is attached to the widget and travels with it.

### 7.3 Values

- Bare numbers are pixels.
- Colors are hex (`#4f46e5`) or named (`orange`).
- Theme tokens are `theme.name`.
- A style that reads a `var` updates through a CSS custom property or a direct style write. A static value is written once.

### 7.4 Global theme

`theme` blocks in the entry file define the app’s theme:

```
theme
  primary: #4f46e5
  surface: #f4f4f8
  text: #111111
  gap: 8

theme dark
  surface: #1c1c24
  text: #f2f2f2
```

- The unnamed `theme` is the base. It declares every token, and each token’s type comes from its value.
- A named theme (`dark`) may override tokens, using existing names with matching types.
- The starting theme follows the operating system: `dark` if it exists and the system prefers it, otherwise the base.
- `use_theme("dark")` switches theme at runtime; `use_theme("")` returns to the base.

### 7.5 Local themes

`theme` blocks in any other file are local to that file’s widget:

```
theme
  primary: #16a34a
```

- A local theme overrides app tokens for the widget and everything inside it. A child inherits its parent’s effective theme unless it declares its own, and the nearest declaration wins.
- A local theme may only override existing tokens, with the same type. An unknown or mistyped token is a compile error.
- A local `theme dark` applies when the app’s active theme is `dark`.
- The local theme belongs to the widget, not to the place it is used.
- Hidden widgets cannot declare themes.

### 7.6 How styles compile

- A static value that HTML can express becomes an attribute: `width` and `height` on `image`, `placeholder`, `rows`, `href`, `alt`, `src`, `id`.
- Anything else becomes CSS. A rule keyed by an id becomes `#id { ... }`; inline arguments without an id become generated classes, de-duplicated across the app.
- A reactive value becomes a CSS custom property.
- The global theme compiles to `:root { --primary: ...; }`, with each named theme as an override selected by a `data-theme` attribute. A local theme sets custom properties on the widget’s root element, and CSS inheritance carries them inward.

## 8. Modules, imports and JavaScript interop

### 8.1 Importing a directory

An import names a **directory**. Every widget declared in a `.wsp` file directly inside it becomes usable under its declared name:

```
import "./ui"          // ui/counter.wsp, ui/card.wsp ...

widget App
  @Card
    @Counter start: 10
```

- Paths are relative to the importing file, start with `./` or `../`, and do not end in `.wsp`. Subdirectories are not included; import them separately (`import "./ui/forms"`).
- `as` renames the import into a prefix: `import "./ui" as ui` makes the widgets usable as `@ui.Counter` and `ui.Lexer.peek()`. Use it when two directories declare the same widget name; an unresolved clash is a compile error that names both files.
- Widgets in the **same directory** as a file are visible to it without an import.
- Two widgets with the same name in one directory are a compile error.
- A circular import between directories is a compile error. Widgets in one directory may use each other freely, as long as no widget invokes itself through a cycle at startup.
- There is no `export` keyword. A widget is exported when another directory imports it, and only widgets that are actually used are emitted.
- Imports outside the project (the standard library, packages) are not part of Core. The working sketch is `import "std/fs"` and `import "pkg:name"` (section 12).

### 8.2 What travels with a widget

Declarations at the top level of a file (helper `fn`s, classes, enums, constants, `extern` bindings), the local theme and the `styles` block with its ids are attached to the file’s widget and private to it. Declarations **inside** a widget body are its members. Other files reach a visible widget’s `static` members, and every member of a hidden widget, through the widget’s name: `Ast.Expr.Num(1)`, `Strings.pad(s, 4)`. So to share a helper, class or enum, declare it inside a widget, usually a hidden one.

### 8.3 `extern` blocks

An `extern` block binds functions and widgets written in JavaScript. It names a host file, relative to the Wisp file, and declares typed signatures:

```
extern "./host/fs.js"
  fn read_text(path: string) -> result<string, string>
  fn write_text(path: string, text: string) -> result<void, string>
  fn list_dir(path: string, done: fn(list<string>) -> void)
  widget CodeEditor(value: string, on_change: fn(string) -> void)
```

- Each declared name must be a named export of the host file. The compiler bundles the host file into the output once, however many files bind it.
- Bindings are attached to the file’s widget like any helper. A project usually wraps them in a hidden widget (`Fs`) that other files call.
- Values crossing the boundary may be primitives, `list`, `map`, `T?`, `result`, plain object literals and `fn` types. Classes and enums do not cross. A `result` from JavaScript is the object `{ok: value}` or `{err: error}`.
- Wisp trusts the declared types and checks them in development builds only.
- An extern **function** may be synchronous, or asynchronous through a callback parameter.
- An extern **widget** is a JavaScript function `(el, props) => ({update, destroy})`. Wisp creates the element `el`, calls the function once, calls `update(props)` when an argument changes, and `destroy()` when the widget leaves the screen. It accepts the base properties, which apply to `el`.

Host files may use only what the target provides: browser APIs for web builds, the runtime’s APIs for `--target script`.

## 9. Built-ins, tests and compile-time code

### 9.1 Built-ins

Built-in elements are invoked with `@` like user widgets (section 4.7). Core also has a handful of built-in functions and statements, always in scope:

| Name | Meaning |
|---|---|
| `print x` | writes a line: the browser console on web builds, standard output on `--target script` |
| `int(x)`, `float(x)` | number conversion (section 3.3) |
| `int.parse(s)`, `float.parse(s)`, `string.from_code(n)` | parsing and characters (section 3.4) |
| `ok(x)`, `err(e)` | build a `result` (section 3.10) |
| `after(ms, f)`, `cancel(id)` | timers (section 5.4) |
| `use_theme(name)` | switches theme (section 7.4) |
| `save`, `load`, `download`, `download_zip`, `pick_files`, `wisp_build`, `wisp_fmt` | browser services, web target only (section 9.4) |

Everything else, such as file access, process arguments, math beyond operators and string padding, belongs in the standard library, whose contents are still open (section 12).

### 9.2 Tests

A `test` block names a check and holds ordinary logic. `assert` stops the test with its message when the condition is false.

```
test "peek returns the first character"
  Lexer.reset("ab")
  assert Lexer.peek() == "a"
  assert Lexer.pos == 0, "peek must not move"
```

- `test` blocks sit after the widget and before `styles`. They can use the file’s private helpers.
- `wisp test` finds every `test` block under a path, runs each one in a fresh program under the script target, and reports passes, failures and `line:col` for each failed `assert`.
- Tests are never included in `wisp build` output.
- `assert cond` or `assert cond, "message"` may also be used outside tests. In a development build a failure stops the program; release builds remove asserts.

### 9.3 Compile-time code and macros (after self-hosting)

`comptime`, `macro` and `quote` are reserved in Core and ship only once the Wisp compiler builds itself. The Rust compiler never implements them. Both stay as light as possible:

1. **`comptime` functions and constants.** A pure function marked `comptime` runs during the build and its result is baked into the output, for example a lookup table. It may only take and return constants, may not read files or call `extern`, and stops with an error after a fixed step limit.
2. **Hygienic macros.** A `macro` receives syntax nodes and returns new ones, built with `quote` and `$name` splices. Names a macro creates can never clash with the user’s names. There is one macro form only, with no reader macros or custom syntax, so code always parses the same way.

The exact syntax for both is set in a later spec.

### 9.4 Browser services

Built-in functions for things a page can only do through the browser. They exist on the web target only; under `--target script` they are compile errors. Each one adds its runtime code to the page only when the program calls it.

| Function | Does |
|---|---|
| `save(key: string, value: T)` | stores `value` in the browser (`localStorage`), surviving reloads |
| `load(key: string, fallback: T) -> T` | reads what `save` stored, or `fallback` if nothing is stored or it cannot be read |
| `download(name: string, text: string)` | offers `text` as a file download |
| `download_zip(name: string, files: map<string,string>)` | offers the files, by path, as a `.zip` download |
| `pick_files(accept: string, done: fn(map<string,string>) -> void)` | opens the file picker and calls `done` with each chosen file's text, by name. A chosen `.zip` is expanded into its files. `accept` is a list such as `".wsp,.zip"` |
| `wisp_build(entry: string, files: map<string,string>, done: fn(string, list<Problem>) -> void)` | compiles a Wisp program given as files, and calls `done` with the page's HTML (`""` on failure) and its problems |
| `wisp_fmt(source: string, done: fn(string, list<Problem>) -> void)` | formats one file, and calls `done` with the result (`""` on failure) and its problems |

- `T` for `save` and `load` is a number, `string`, `bool`, or a list, map (with `string` keys) or nullable of those. What `load` reads is trusted to have the type of `fallback`. `load` takes the type of its `fallback` from where its result goes, so `var files: map<string,string> = load("files", {})` works.
- `Problem` is a built-in type with the fields `file`, `msg` and `note` (`string`, `note` is `""` when there is none) and `line`, `col` and `len` (`int`, counted in characters from 1). It cannot be constructed.
- `wisp_build` and `wisp_fmt` run the real compiler, built to WebAssembly from `wispc-wasm/`. They load `wispc.wasm` from next to the page (list it in the `app` block's `files`) and run it in a background worker, so a build never blocks the page.

## 10. Targets, toolchain and compiler

### 10.1 Web target (default)

`wisp build app.wsp` writes an output folder with one `.html` file, plus `.js` and `.css` files when needed. The compiler lowers each construct to the cheapest thing that works:

1. A widget with no reactive state and only constant conditions compiles to plain HTML, with no JavaScript.
2. A reactive widget compiles to HTML for the first render plus a small update script that touches only the nodes that read changed state.
3. Styles become HTML attributes where possible and CSS otherwise; themes become CSS custom properties.
4. The deep proxy, the timer helper and each `extern` host file are emitted only when used.
5. Only widgets that are reached from the root, directly or through imports, are emitted.

There is no virtual DOM. A program that uses no reactive state emits only HTML and CSS.

### 10.2 Script target

`wisp build main.wsp --target script` writes one JavaScript file that runs from the command line on **Node, Deno and Bun**. The output contains a thin host layer for each of the three runtimes and picks the right one at startup, so the same file runs on all of them.

```
hidden widget Main
  fn main(args: list<string>) -> int
    print "hello from Wisp"
    return 0
```

- The entry file’s widget must be a hidden widget with `fn main(args: list<string>) -> int`. `args` excludes the runtime and script path; the return value is the exit code.
- Visible widgets, `@` invocations and themes are compile errors under this target.
- Reactivity is off: `var`s are plain fields and no proxy is emitted.
- `print` writes to standard output. Files, standard error, environment and process exit come from the standard library through `extern` host files.
- `wisp run main.wsp --target script` builds and runs it in one step, using the first runtime it finds (Node, then Deno, then Bun), or the one named with `--runtime`.

### 10.3 Installable apps (`--pwa`)

`wisp build app.wsp --pwa` adds a web app manifest and a service worker that caches every output file, so the app installs and works offline. It reads an `app` block in the entry file:

```
app
  name: "DuskWisp"
  short_name: "DuskWisp"
  icons: ["icons/wisp-192.png", "icons/wisp-512.png"]
  color: theme.primary
  files: ["compiler.wasm"]
```

- `name` is required; the rest are optional. `files` lists extra files to copy and cache.
- Without `--pwa`, the `app` block only sets the page title.

### 10.4 Command-line tool

| Command | What it does |
|---|---|
| `wisp build app.wsp` | compiles to an output folder; `--target script`, `--pwa`, `--release` |
| `wisp run app.wsp` | builds, serves locally and rebuilds on change (web), or builds and runs (script) |
| `wisp check app.wsp` | type-checks only; `--json` prints each error as file, line, column, code, message and suggested fix |
| `wisp test [path]` | runs `test` blocks |
| `wisp fmt [path]` | formats source |
| `wisp new myapp` | creates a starter project |

A development build keeps runtime checks (index bounds, `extern` type checks, `assert`); `--release` removes them and minifies.

### 10.5 Compiler and bootstrap

- `wispc` is written in Rust as a single crate using only the standard library. It reads files through a small source-provider interface, so the same code can be built to WebAssembly for the browser.
- Pipeline: lexer with an indentation layout pass, recursive-descent parser with a Pratt loop for expressions, module loader, resolver, type checker, reactivity analysis, then HTML, CSS and JS code generation.
- The Rust compiler implements all of Wisp Core and is then **frozen** as the permanent bootstrap compiler: once the Wisp-written compiler reproduces itself byte for byte, Rust `wispc` receives bug fixes only.
- **Bootstrap rule:** the compiler’s own source may use a language feature only one release after that feature ships. This is why `comptime` and macros never need to exist in Rust `wispc`.

### 10.6 Layout rules for the lexer

- Keep an indentation stack starting at `[0]` and a bracket-depth counter. While depth is above zero, discard newlines and indentation.
- Skip blank and comment-only lines before comparing indentation.
- A deeper level pushes and emits `INDENT`; a shallower level pops and emits one `DEDENT` per level. A level not on the stack is an error.
- At end of file, emit a final `NEWLINE`, the remaining `DEDENT`s, then `EOF`. A tab is an error with a clear message.

## 11. Grammar and examples

### 11.1 Grammar (EBNF, reference only)

The parser is hand-written; this grammar documents it and is not a generator input. `NL`, `INDENT` and `DEDENT` come from the layout pass.

```
Program    ← Import* Extern* AppBlock? RootLine? ThemeDecl* Item* Test* StylesBlock?
Import     ← 'import' STRING ('as' IDENT)? NL
Extern     ← 'extern' STRING NL INDENT (ExternFn | ExternWidget)+ DEDENT
ExternFn   ← 'fn' IDENT '(' Params? ')' ('->' Type)? NL
ExternWidget ← 'widget' IDENT ('(' Params? ')')? NL
AppBlock   ← 'app' NL INDENT (IDENT ':' Expr NL)+ DEDENT
RootLine   ← '@' IDENT NL
Item       ← WidgetDecl | FuncDecl | ClassDecl | EnumDecl | ('const'|'let') VarRest | Print
Test       ← 'test' STRING Block
Block      ← NL INDENT Stmt+ DEDENT

ThemeDecl  ← 'theme' IDENT? NL INDENT (IDENT ':' Expr NL)+ DEDENT
StylesBlock← 'styles' NL INDENT StyleRule+ DEDENT
StyleRule  ← IDENT NL INDENT (IDENT ':' Expr NL)+ DEDENT

WidgetDecl ← 'hidden'? 'widget' IDENT ('(' Params? ')')? NL INDENT WidgetItem+ DEDENT
WidgetItem ← VarDecl | 'static'? FuncDecl | ClassDecl | EnumDecl | ViewItem
ViewItem   ← Invoke | Show | Hide | ViewFor | Handler
Invoke     ← '@' Target Args? (NL INDENT ViewItem+ DEDENT)?
Target     ← IDENT ('.' IDENT)* | 'children'
Args       ← Arg (',' Arg)*
Arg        ← (IDENT ':')? Expr
Show       ← ('show'|'hide') Expr NL INDENT ViewItem+ DEDENT ('else' NL INDENT ViewItem+ DEDENT)?
ViewFor    ← 'for' IDENT 'in' Expr NL INDENT ViewItem+ DEDENT
Handler    ← EVENT (IDENT | STRING)? Block      // EVENT: click hover change submit key message

EnumDecl   ← 'enum' IDENT NL INDENT Case+ DEDENT
Case       ← IDENT ('(' Params ')')? NL
ClassDecl  ← 'class' IDENT ('extends' IDENT)? NL INDENT Member+ DEDENT
Member     ← 'construct' '(' Params? ')' Block | 'static'? FuncDecl | VarDecl
           | 'get' IDENT '->' Type Block | 'set' IDENT '(' Param ')' Block

Stmt       ← VarDecl | If | While | For | Match | Return | 'break' | 'continue'
           | Print | Assert | Assign | ExprStmt
VarDecl    ← ('var'|'let'|'const') IDENT (':' Type)? ('=' Expr)?
FuncDecl   ← 'fn' IDENT '(' Params? ')' ('->' Type)? Block
Params     ← Param (',' Param)*
Param      ← IDENT ':' Type ('=' Expr)?
Type       ← IDENT ('<' Type (',' Type)* '>')? '?'? | 'fn' '(' (Type (',' Type)*)? ')' '->' Type
If         ← 'if' Expr Block ('else' (If | Block))?
While      ← 'while' Expr Block
For        ← 'for' IDENT 'in' Expr Block
Match      ← 'match' Expr NL INDENT Arm+ ('else' Block)? DEDENT
Arm        ← Pattern (',' Pattern)* Block
Pattern    ← IDENT ('(' (IDENT | '_') (',' (IDENT | '_'))* ')')? | NUMBER | STRING
Return     ← 'return' Expr?
Print      ← 'print' Expr
Assert     ← 'assert' Expr (',' Expr)?
Assign     ← LValue ('='|'+='|'-='|'*='|'/='|'%=') Expr | LValue ('++'|'--')

Expr       ← 'try' Expr | Ternary
Ternary    ← Or ('?' Expr ':' Expr)?
Or         ← And ('or' And)*
And        ← Rel ('and' Rel)*
Rel        ← BitOr (('<'|'<='|'>'|'>='|'=='|'!='|'is'|'in') BitOr)*
BitOr      ← BitXor ('|' BitXor)*
BitXor     ← BitAnd ('^' BitAnd)*
BitAnd     ← Shift ('&' Shift)*
Shift      ← Range (('<<'|'>>') Range)*
Range      ← Add ('..' Add)?
Add        ← Mul (('+'|'-') Mul)*
Mul        ← Pow (('*'|'/'|'%') Pow)*
Pow        ← Unary ('**' Pow)?
Unary      ← ('not'|'-') Unary | Call
Call       ← Primary ('(' Args? ')' | '.' IDENT | '[' Expr ']')*
Primary    ← 'this' | 'super' | IDENT | NUMBER | STRING | COLOR | 'true' | 'false' | 'null'
           | '[' (Expr (',' Expr)*)? ']' | '{' (IDENT (':' Expr)? (',' IDENT (':' Expr)?)*)? '}'
           | '(' Params? ')' '=>' Expr | '(' Expr ')'
```

### 11.2 Example: an app

Two directories. `app.wsp` is the entry file, so its widget is the root and its theme is global. `ui/counter.wsp` is imported with its directory.

**app.wsp**

```
import "./ui"

theme
  primary: #4f46e5
  surface: #f4f4f8
  text: #111111
  gap: 8

theme dark
  surface: #1c1c24
  text: #f2f2f2

widget App
  var name: string = ""

  @column padding: 24, cross_align: center
    key "ctrl+d"
      use_theme("dark")
    @text "Wisp demo", size: 28, id: title
    @input bind: name, placeholder: "your name"
    show name != ""
      @text "hello, $name"
    @Counter
    @Counter start: 10

styles
  title
    color: theme.primary
```

**ui/counter.wsp**

```
theme
  primary: #16a34a

widget Counter(start: int = 0)
  var n: int = start
  var history: list<int> = []

  @column spacing: theme.gap, id: box
    @text "count: $n", id: label
    @button "++", id: inc
      click
        history.push(n)
        n += 1
    show n > 9
      @text "double digits", color: orange
    else
      @text "keep going"
    @text "presses: ${history.length}"

styles
  box
    bg: theme.surface
    padding: 16
    radius: theme.gap
  label
    size: 20
    color: theme.text
  inc
    bg: theme.primary
    color: white
    radius: 4
```

`theme.primary` is indigo in `App` and green inside `Counter`. Most of `App` compiles to plain HTML; `Counter` gets an update script for its label, its `show` block and its last text, and `history` is wrapped in the deep proxy.

### 11.3 Example: a script

A word counter for the command line, using a hidden widget, an enum, `match`, `result`, `extern` and a test.

**main.wsp**

```
extern "./host/fs.js"
  fn read_text(path: string) -> result<string, string>

enum Stat
  Words(n: int)
  Empty

fn count(text: string) -> Stat
  var n = 0
  for part in text.split(" ")
    if part.trim() == ""
      continue
    n += 1
  return n == 0 ? Stat.Empty : Stat.Words(n)

hidden widget Main
  fn main(args: list<string>) -> int
    if args.length != 1
      print "usage: wc <file>"
      return 2
    match read_text(args[0])
      ok(text)
        match count(text)
          Words(n)
            print "$n words"
          Empty
            print "empty file"
        return 0
      err(e)
        print "cannot read: $e"
        return 1

test "counts words and skips extra spaces"
  assert count("a  b c") == Stat.Words(3)
  assert count("   ") == Stat.Empty
```

**host/fs.js**

```
import { readFileSync } from "node:fs";
export function read_text(path) {
  try { return { ok: readFileSync(path, "utf8") }; }
  catch (e) { return { err: String(e.message) }; }
}
```

`node:fs` works on Node, Deno and Bun, so this host file serves all three. Build with `wisp build main.wsp --target script`, then run `node main.js notes.txt`, `deno run --allow-read main.js notes.txt` or `bun main.js notes.txt`.

## 12. Open questions

Four questions are still open:

- [ ] **Standard library and packages.** What goes in `std` (likely `fs`, `os` for arguments, environment and standard error, `math`, string helpers), and how packages work. The sketch is `import "std/fs"` and `import "pkg:name"`, with packages fetched from Git tags before any hosted registry. This reverses v0.4’s “no standard library, no package manager” rule.
- [ ] **Revealing a hidden widget.** How a developer turns on the inspector for a hidden widget. The working sketch is `wisp run --show-hidden`, with `@Lexer show: true` as a per-widget option.
- [ ] **Custom runtime scope.** Whether the custom runtime study aims at a single download (an engine such as QuickJS plus Wisp’s host functions) or something broader.
- [ ] **Carried over from v0.4.** Whether local themes may add new tokens, and whether `bind` should accept numbers.

Writing this spec also needed some small choices that no earlier decision covers. Each is easy to change:

- [ ] With directory imports, `as` names a prefix (`@ui.Counter`), and widgets in the same directory see each other without an import.
- [ ] A hidden widget is a single instance whose members are all reached through its name, with no `static` needed.
- [ ] `try expr` passes an `err` up to the caller, so `result` stays light to use.
- [ ] `match` is a statement, not an expression.
- [ ] Strings are built with `list<string>` and `join` instead of a separate builder type.
- [ ] Ranges use `0..n`, which excludes `n`.
- [ ] Bit operators work on 32 bits, as JavaScript does.
- [ ] A script’s entry is `fn main` in a hidden widget, and one output file runs on all three runtimes.
- [ ] Event names and `app` are contextual words, so they stay usable as ordinary names.

