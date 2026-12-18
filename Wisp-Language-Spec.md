# Wisp

A lightweight, statically typed language for building web GUI applications. Wisp source compiles to HTML, CSS and a tiny JavaScript runtime. The compiler is written in Rust.

Status: draft v0.6. Section 19 lists which points were decided and which are interpretations to confirm. v0.5 adds `textarea`, `frame` and `scroll`, the `key` event, timers, JavaScript interop (section 20) and installable apps (section 21). v0.6 adds browser services: storage, files and the compiler itself (section 22), the frame `message` event and `string.replace`.

## 1. Mission

A Flutter-like, widget-centric language that ships tiny, needs no third-party libraries, uses short bracket-free code, never spends work on hidden parts of the UI, and makes OOP optional.

## 2. Goals and non-goals

**Goals**
- Compact output: a single `.html` file (or `.html` plus `.js`), with a runtime of a few KB.
- Static-first output: anything that never changes compiles to plain HTML with no JavaScript.
- Zero third-party dependencies for users, and none in the compiler beyond Rust's standard library.
- Minimal syntax: indentation blocks, no semicolons, no braces for blocks, no parentheses around conditions.
- One file, one widget. Widgets are classes, and everything else in a file is attached to its widget.
- Widgets are first-class. Hidden widgets cost nothing.
- Static typing with local inference.
- Theming in V1, global and local.
- Errors with `line:col` and a source excerpt.

**Non-goals (for now)**
- Native or LLVM targets. The browser JIT-compiles the generated JavaScript, so a separate JIT is unnecessary.
- User-defined generics. Only `list<T>` and `map<K,V>` are generic.
- A virtual DOM.
- Support for browsers without `Proxy`.
- A standard library or a package manager.

## 3. Output model

The compiler lowers each construct to the cheapest thing that works:

1. **Static widgets** (no reactive state, constant `show`/`hide` conditions) compile to plain HTML. No JavaScript.
2. **Reactive widgets** compile to HTML for the initial render, plus a small update script that changes only the DOM nodes that read changed state.
3. **Styles** compile to HTML attributes where HTML can express them (see 11.4) and to CSS otherwise.
4. **Themes** compile to CSS custom properties.
5. **Modules** bundle into one output. Only widgets that are imported and invoked are emitted.

The browser's engine provides the JIT. There is no virtual DOM.

## 4. Lexical rules

- Spaces only for indentation. A tab is an error.
- Blocks are opened by an indented line after a block keyword. No trailing `:`, no braces.
- Blank lines and comment-only lines are ignored for indentation.
- Inside `()`, `[]` and `{}`, newlines and indentation are ignored.
- A newline ends a statement. It does not if the line ends in a binary operator or `,`, or if the next line starts with `.`.
- No semicolons.
- Dedenting to a level that was never opened is an error.
- Comments: `// line` and `/* block */`.
- Strings: `"..."` or `'...'`. Interpolation: `"count: $n"` for names, `"${a + b}"` for expressions.
- Numbers: `42`, `3.14`, `1e9`. A bare number used as a size means pixels.
- Colors: hex literals `#rgb`, `#rrggbb`, `#rrggbbaa`, and named colors (`red`, `white`, `orange`, and so on). Named colors are predeclared constants of type `color`.
- Element names, built-in property names and event names are all lowercase. Multi-word names use snake_case (`main_align`). User widgets are conventionally capitalized (`Counter`).

**Keywords**

```
widget show hide else for in if while return class extends super this
static get set construct var let const fn true false null is and or not
import as print theme styles click change submit hover
```

There is no `export` or `from`. See section 7.

**Operators**

```
+  -  *  /  %  **            math
<  <=  >  >=  ==  !=  is  in relational
and  or  not                  logic
=  +=  -=  *=  /=  %=         assignment
++  --                        statements only
?  :  =>  ->  .  ,  (  )  [  ]  {  }
@                             invokes a widget
```

Unary `*` is not an operator.

## 5. Types

**Primitives**

| Type | Meaning |
|---|---|
| `int` | whole number (a JavaScript number, exact up to 2^53) |
| `float` | decimal number |
| `string` | text |
| `bool` | `true` or `false` |
| `color` | a color value |
| `void` | no value (function return only) |

**Composite**

```
list<T>   map<K,V>   T?   widget   fn(A, B) -> R
```

- `T?` is nullable. `null` only fits a nullable type.
- Declarations may omit the type when it can be inferred: `var n = 0` is `int`.
- Function signatures must be annotated.
- Bare names such as `center` or `space_between` are accepted where the expected type is an alignment enum. The type checker knows the expected type from the property.
- A 64-bit `bigint` is deferred.

**Division and conversion**
- `/` always produces a `float`: `3 / 2` is `1.5`.
- `int(x)` converts to `int` by truncating toward zero: `int(3 / 2)` is `1`, `int(-3 / 2)` is `-1`.
- `float(x)` converts to `float`: `float(3 / 2)` is `1.5`.
- Assigning a `float` to an `int` without `int(...)` is a compile error, so an integer result is always explicit.
- `%` on two `int`s gives an `int`.

## 6. Program structure

**One file is one module, and one module defines exactly one widget.** A file contains, in this order:

1. `import` lines, then optional `extern` blocks (section 20).
2. Optional `theme` blocks and, in the entry file, an optional `app` block (section 21). In the entry file they are the app's global theme. In any other file they are that widget's local theme (section 12).
3. The widget declaration, plus its attached helpers: `fn`, `class`, `const` and `let` declarations, and top-level `print` statements that run once when the page loads.
4. At most one `styles` block, which must be last in the file.

"Attached" means a helper belongs to the file's widget. It is private, ships with the widget, and cannot be imported by itself.

A file with no widget, or with two, is a compile error.

## 7. Widgets, `@`, modules and imports

### 7.1 Widgets are classes

A widget is a class in the object model:
- Its parameters are constructor arguments.
- Its `var`s are fields (reactive, see section 8).
- Its `fn`s are methods. A `static fn` is a method on the widget itself.
- Each `@` invocation creates an instance.
- Inheritance is not in V1.

A widget is declared like a named value and is first-class. It can be stored in a variable, passed as a parameter of type `widget`, and invoked by name:

```
widget Counter(start: int = 0)
  ...
```

### 7.2 `@` invokes a widget

**`@` invokes a widget. Nothing is shown on screen unless it is invoked with `@`.** This applies to built-in elements and to user widgets alike: `@text`, `@column`, `@Counter`.

Arguments follow the target on the same line. Positional arguments come first, then named arguments (`name: value`), separated by commas. An indented block under an invocation holds that widget's children, event clauses, and `show`, `hide` and `for` blocks.

**Nesting.** Any widget can contain other widgets. A user widget that receives children renders them where it writes `@children`:

```
widget Card
  @column padding: 16
    @children
```

Used as:

```
@Card
  @text "inside the card"
```

### 7.3 Modules and imports

- **File = module = one widget.** The file's widget is its only importable thing.
- **Import syntax:** `import "./counter.wsp"` binds the widget declared in that file, under its declared name (`Counter`). Rename it with `as`: `import "./counter.wsp" as Panel`.
- Paths are relative to the importing file and must end in `.wsp`.
- **There is no `export` keyword.** A widget is exported automatically if, and only if, another file imports it.
- **Everything else is attached to the widget.** Helper functions, classes, constants, the local theme, the `styles` block and the ids all belong to that widget, are private to it, and travel with it when it is imported.
- **Entry file.** The file passed to `wisp build` is the entry. Its widget is rendered as the app's root automatically, so there is no explicit root invocation.
- **Cycles.** A circular import is a compile error.
- **Bundling.** Everything bundles into one output, and only the widgets that are imported and invoked are emitted.
- **Ids.** Ids are file-local. The compiler renames them on output (for example `box` becomes `box_2f9a`) so two files can both use `box`.
- **Sharing non-UI logic.** Because widgets are classes, shared functions go in a widget as `static fn` and are called as `Name.fn(x)` after importing it. A widget with no view nodes renders nothing.

### 7.4 Base properties

Every widget, built-in or user-defined, accepts these named arguments:

| Property | Type | Meaning |
|---|---|---|
| `id` | name | identifier for rules in the `styles` block |
| `x`, `y`, `right`, `bottom` | `int` | location in pixels, Flutter-style: like `Positioned`'s `left`, `top`, `right`, `bottom`. Only valid on a direct child of a `stack` (see section 10); anywhere else it is a compile error |
| `width`, `height` | `int` | size in pixels |
| `color` | `color` | foreground (text) color |
| `bg` | `color` | background color |
| `padding` | `int` or `list<int>` | inner space |
| `margin` | `int` or `list<int>` | outer space |
| `alignment` | alignment | position of the widget's content |
| `flex` | `int` | share of free space in a `row` or `column` parent |
| `radius` | `int` | corner radius |
| `opacity` | `float` | 0.0 to 1.0 |

`padding` and `margin` take one number for all sides, two for vertical and horizontal, or four for top, right, bottom, left.

### 7.5 Conditional display

Inside a widget:
- `show cond` followed by an indented block mounts its children while `cond` is true. It may have an `else` at the same indentation.
- `hide cond` is sugar for `show not cond`.
- The subtree is not created while hidden, so hidden parts cost nothing at runtime. Constant conditions are pruned at compile time.
- Plain `if` is for ordinary logic and cannot contain `@` invocations.

### 7.6 `for` loops

Wisp has two kinds of `for`.

**A logic `for`** loops over a list in ordinary code and draws nothing:

```
for item in items
  total += item
```

**A view `for`** is used inside a widget's view and draws one widget per item:

```
for todo in todos
  @text todo.title
```

**Matching items to on-screen widgets.** When a list changes (an item is added, removed or moved), the runtime must decide which widget belongs to which item. Wisp matches by **identity**:
- For lists of objects and class instances, each item is its own key. The deep proxy from section 8 gives every object a stable identity, so this works with no extra syntax. Removing an item from the middle removes exactly that item's widget, and every other row keeps its state (typed text, focus).
- Plain numbers and strings have no identity, so for `list<int>` and `list<string>` the runtime matches by value when the values are unique and by position otherwise.
- A key can be given explicitly to override either rule:

```
for todo in todos, key: todo.id
  @text todo.title
```

Two items with the same key in one list is a runtime error in development builds.

## 8. State and reactivity

- Every `var` declared directly inside a widget body is reactive. `let` and `const` are not.
- Widget parameters are reactive inputs. When a parent's state changes, the children that read it update.
- Reads inside the view subscribe that spot to the variable. Writes update only the DOM nodes that read it.

**Mutation tracking is Vue-style and complete.** Every change to a reactive value updates the screen, whichever way it was made:

```
n += 1                  // assignment
user.name = "Sam"       // field assignment
items.push(x)           // built-in mutator
let a = items
a.push(y)               // through an alias
update(items)           // inside a function that mutates its argument
```

Implementation:
- Reactive variables of primitive type compile to direct setter calls. No overhead.
- Reactive variables whose type is `list`, `map` or a class are wrapped at runtime in a small deep proxy. The raw object is never exposed, so every alias shares the same proxy and every mutation is seen.
- The proxy code is emitted only when a program declares such a variable. Programs that don't use them pay nothing.
- Static types tell the compiler which variables need the proxy.

Known tradeoff: `Proxy` is required in the browser, and it adds a few hundred bytes of runtime when used (size to be measured).

## 9. Events and input binding

Five events. An event clause is a line inside a widget invocation's block:

```
@button "++"
  click
    n += 1
```

| Event | Fires | Clause parameter |
|---|---|---|
| `click` | any widget is clicked | none |
| `hover` | pointer enters or leaves | optional `bool` (`true` on enter) |
| `change` | `input` value changes | the new `string` |
| `submit` | `input` receives Enter | none |
| `key "ctrl+s"` | a key combination is pressed while focus is inside the widget | none |
| `message` | the page inside a `frame` sends a string with `parent.postMessage` | the `string` |

`click`, `hover` and `key` work on every widget. `change` works on `input` and `textarea`, `submit` on `input`, and `message` on `frame`. An event clause that isn't valid for the element is a compile error.

**`key`.** The string names one key, optionally after modifiers joined with `+`: `"ctrl+s"`, `"shift+tab"`, `"enter"`, `"escape"` (or `"esc"`), `"alt+arrowup"`, `"ctrl+space"`. Case does not matter. The modifiers are `ctrl`, `alt` and `shift`, and `ctrl` also matches Cmd on macOS. Key names are the browser's `KeyboardEvent.key` in lowercase. A combination matches only with exactly its modifiers, so `"ctrl+s"` does not fire for Ctrl+Shift+S. When it matches, the browser's default action (such as saving the page) is cancelled. The clause listens on the widget, so it fires when the focused element is the widget or inside it. `key` is not a keyword: it is recognised only at the start of a view line followed by a string.

```
@textarea bind: source
  key "ctrl+s"
    save()
```

### Timers

- `after(ms: int, f: fn() -> T) -> int` runs `f` once, about `ms` milliseconds later, and returns an id.
- `cancel(id: int)` stops a timer that has not run yet. Cancelling one that already ran does nothing.

Rebuilding 300 ms after typing stops:

```
@textarea bind: source
  change v
    cancel(pending)
    pending = after(300, () => rebuild())
```

### Input binding

An `input` can be connected to a variable in two ways. Both are supported.

**Regular (one-way plus event).** `value:` shows a variable, and a `change` clause writes back:

```
@input value: name
  change v
    name = v
```

**Two-way (`bind`).** One argument does both directions:

```
@input bind: name
```

Rules for `bind`:
- It accepts only a reactive `var`. Anything else is a compile error.
- In V1 the variable must be a `string`.
- Typing updates the variable, and changing the variable in code updates the box.
- `bind` and `value` on the same input is a compile error.
- A `change` clause may be added alongside `bind`. It runs after the variable is written.

## 10. Element table (V1)

| Element | HTML | Positional | Named | Children |
|---|---|---|---|---|
| `text` | `<span>` | `value: string` | `size: int`, `bold: bool` | no |
| `button` | `<button>` | `label: string` | none | no |
| `input` | `<input>` | none | `value: string` or `bind: string`, `placeholder: string` | no |
| `textarea` | `<textarea>` | none | `value: string` or `bind: string`, `placeholder: string` | no |
| `frame` | `<iframe>` | none | `html: string`, `sandbox: bool` | no |
| `scroll` | `<div>` flex, vertical, scrolls | none | `spacing`, `main_align`, `cross_align` | yes |
| `column` | `<div>` flex, vertical | none | `spacing`, `main_align`, `cross_align` | yes |
| `row` | `<div>` flex, horizontal | none | `spacing`, `main_align`, `cross_align` | yes |
| `stack` | `<div>` | none | `alignment` | yes |
| `image` | `<img>` | `src: string` | `alt: string` | no |
| `link` | `<a>` | `label: string` | `href: string` | no |

All elements also accept the base properties in section 7.4.

- **`textarea`** is a multi-line `input`. `bind`, `value` and `change` work as they do on `input` (section 9).
- **`frame`** shows a whole HTML document, given as a string, in its own frame (`srcdoc`). It is sandboxed by default: scripts in it run, but it cannot reach the page that holds it. `sandbox: false` removes the sandbox. `sandbox` must be written as `true` or `false`.
- **`scroll`** is a `column` whose content scrolls when it is larger than the box. Give it a `height` (or `flex`) so it has a size to scroll within.

**`stack` and positioning (Flutter-style).** A `stack` layers its children on top of each other, like Flutter's `Stack`.
- A child with `x`, `y`, `right` or `bottom` is *positioned*: it is placed at that offset in pixels from the stack's edges, and it does not affect the stack's size.
- A child with none of those is *non-positioned*: it is laid out by the stack's `alignment` (default `top_left`), the stack sizes itself to the largest non-positioned child, and later children draw over earlier ones.
- `x` and `y` are measured from the left and top edges, `right` and `bottom` from the right and bottom edges. Setting `x` and `right` together with no `width` stretches the child, as in Flutter.
- Using any of these four properties on a widget whose parent is not a `stack` is a compile error.
- Lowering: the stack is a CSS grid whose non-positioned children share one cell, and positioned children become `position: absolute` with `left`, `top`, `right`, `bottom`.

```
@stack width: 200, height: 120
  @image "bg.png"
  @text "title", x: 12, y: 8
  @button "close", right: 8, y: 8
```

**Flutter-style layout vocabulary**

| Property | Values | Notes |
|---|---|---|
| `spacing` | `int` | gap between children of a `row` or `column` |
| `main_align` | `start`, `center`, `end`, `space_between`, `space_around`, `space_evenly` | along the main axis |
| `cross_align` | `start`, `center`, `end`, `stretch` | across the main axis |
| `alignment` | `center`, `top_left`, `top_right`, `bottom_left`, `bottom_right` and so on | where content sits |
| `flex` | `int` | like Flutter's `Expanded` |
| `padding`, `margin` | `int` or `list<int>` | like `EdgeInsets` |
| `width`, `height` | `int` | like `SizedBox` |

## 11. Styling

Three layers, applied in this order (later wins): the theme, rules in the `styles` block, and inline named arguments.

### 11.1 Inline named arguments

```
@text "count: $n", size: 20, color: #333, id: label
```

### 11.2 The `id` and the `styles` block

An element is given an id with `id: name`. At the bottom of the file, a single `styles` block lists rules keyed by id:

```
styles
  label
    size: 20
    color: theme.text
  inc
    bg: theme.primary
    radius: 4
```

Rules:
- Ids are unique within a file. A duplicate id is a compile error.
- A rule for an id that doesn't exist is a compile error.
- An id that appears in an invocation but has no rule is allowed.
- Rule properties use the same names and types as the named arguments. Type checking is the same.
- Inline named arguments override block rules.
- The `styles` block must be the last item in the file.
- The block is attached to the file's widget and travels with it when imported. Ids are renamed on output so they never clash across files.

### 11.3 Values

- Bare numbers are pixels.
- Colors: hex (`#4f46e5`) or named (`orange`).
- Theme tokens: `theme.primary`, `theme.gap`.
- Reactive values (a style that reads a `var`) update through CSS custom properties or direct style writes. Static values are written once.

### 11.4 Lowering: HTML if possible, CSS if needed

For each static style value, the compiler emits:
1. An **HTML attribute** when HTML can express it: `width` and `height` on `image`, `placeholder` on `input`, `href` and `alt`, and `id` itself.
2. A **CSS rule** otherwise. A rule keyed by an id becomes `#id { ... }`. Inline arguments without an id become generated classes, deduplicated across the app.
3. A **CSS custom property** for any value that is reactive.

## 12. Theming (global and local)

Theming is part of V1. **The app has one theme (global). A widget may declare a local theme that overrides it for that widget and everything inside it.**

### 12.1 Global theme

In the entry file, `theme` blocks define the app theme:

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

- The unnamed `theme` is the base. It declares every token, and each token's type is taken from its value.
- A named theme (`dark`) may override tokens. It must use existing token names with matching types.
- Tokens are used as `theme.name` anywhere a value is expected.
- The default theme follows the user's operating-system preference (`dark` if it exists and the system prefers it, otherwise the base).
- `use_theme("dark")` is a built-in that switches themes at runtime.

### 12.2 Local theme

In any file other than the entry file, `theme` blocks are local to that file's widget:

```
theme
  primary: #16a34a
```

- A local theme overrides existing app tokens for the widget and all widgets inside it. A child widget inherits its parent's effective theme unless it declares its own.
- A local override must use a token that exists in the app theme, with the same type. An unknown or mistyped token is a compile error.
- A local `theme dark` applies when the app's active theme is `dark`.
- The local theme is attached to the widget, not to where it is used. Every use of that widget gets it.
- Local themes can only override. They cannot add new tokens in V1.

### 12.3 Lowering

- The global theme compiles to `:root { --primary: ...; }`, with each named theme as an override block selected by a `data-theme` attribute.
- A local theme compiles to custom properties set on the widget's root element. CSS inheritance carries them to everything inside. Local `dark` overrides are selected by the same `data-theme` attribute.

## 13. Grammar (EBNF, documentation only)

The parser is hand-written recursive descent with a Pratt loop for expressions. This grammar is a reference, not a generator input.

```
Program    ← Import* Item* StylesBlock?       // exactly one WidgetDecl among Items
Import     ← 'import' STRING ('as' IDENT)? NEWLINE
Item       ← ThemeDecl | WidgetDecl | FuncDecl | ClassDecl
           | ('const'|'let') VarRest | Print
Block      ← NEWLINE INDENT Stmt+ DEDENT

ThemeDecl  ← 'theme' IDENT? NEWLINE INDENT (IDENT ':' Expr NEWLINE)+ DEDENT
StylesBlock← 'styles' NEWLINE INDENT StyleRule+ DEDENT
StyleRule  ← IDENT NEWLINE INDENT (PropName ':' Expr NEWLINE)+ DEDENT

WidgetDecl ← 'widget' IDENT ('(' Params? ')')? NEWLINE INDENT WidgetItem+ DEDENT
WidgetItem ← VarDecl | FuncDecl | 'static' FuncDecl | ViewItem
ViewItem   ← Invoke | Show | Hide | ViewFor | Handler
Invoke     ← '@' Target Args? (NEWLINE INDENT ViewItem+ DEDENT)?
Target     ← IDENT ('.' IDENT)* | 'children'
Args       ← Arg (',' Arg)*
Arg        ← (IDENT ':')? Expr
Show       ← 'show' Expr NEWLINE INDENT ViewItem+ DEDENT ('else' NEWLINE INDENT ViewItem+ DEDENT)?
Hide       ← 'hide' Expr NEWLINE INDENT ViewItem+ DEDENT ('else' NEWLINE INDENT ViewItem+ DEDENT)?
ViewFor    ← 'for' IDENT 'in' Expr (',' 'key' ':' Expr)? NEWLINE INDENT ViewItem+ DEDENT
Handler    ← ('click'|'hover'|'change'|'submit') IDENT? Block
           | 'key' STRING Block                      // `key` is not a keyword
Extern     ← 'extern' STRING NEWLINE INDENT (ExternFn | ExternWidget)+ DEDENT
ExternFn   ← 'fn' IDENT '(' Params? ')' ('->' Type)? NEWLINE
ExternWidget ← 'widget' IDENT ('(' Params? ')')? NEWLINE
App        ← 'app' NEWLINE INDENT (IDENT ':' Expr NEWLINE)+ DEDENT

Stmt       ← VarDecl | FuncDecl | If | While | For | Return | Print | Assign | ExprStmt
VarDecl    ← ('var'|'let'|'const') IDENT (':' Type)? ('=' Expr)?
FuncDecl   ← 'fn' IDENT '(' Params? ')' ('->' Type)? Block
Params     ← Param (',' Param)*
Param      ← IDENT ':' Type ('=' Expr)?
Type       ← IDENT ('<' Type (',' Type)* '>')? '?'?

ClassDecl  ← 'class' IDENT ('extends' IDENT)? NEWLINE INDENT Member+ DEDENT
Member     ← 'construct' '(' Params? ')' Block | FuncDecl
           | 'get' IDENT '->' Type Block | 'set' IDENT '(' Param ')' Block
           | 'static' FuncDecl | VarDecl

If         ← 'if' Expr Block ('else' (If | Block))?
While      ← 'while' Expr Block
For        ← 'for' IDENT 'in' Expr Block
Return     ← 'return' Expr?
Print      ← 'print' Expr
Assign     ← LValue ('='|'+='|'-='|'*='|'/='|'%=') Expr | LValue ('++'|'--')

Expr       ← Ternary
Ternary    ← LogicOr ('?' Expr ':' Expr)?
LogicOr    ← LogicAnd ('or' LogicAnd)*
LogicAnd   ← Relational ('and' Relational)*
Relational ← Additive (('<'|'<='|'>'|'>='|'=='|'!='|'is'|'in') Additive)*
Additive   ← Multiplicative (('+'|'-') Multiplicative)*
Multiplicative ← Power (('*'|'/'|'%') Power)*
Power      ← Unary ('**' Power)?
Unary      ← ('not'|'-') Unary | Call
Call       ← Primary ('(' Args? ')' | '.' IDENT | '[' Expr ']')*
Primary    ← 'this' | 'super' | IDENT | NUMBER | STRING | COLOR | 'true' | 'false' | 'null'
           | ArrayLit | ObjectLit | FuncLit | '(' Expr ')'
ArrayLit   ← '[' (Expr (',' Expr)*)? ']'
ObjectLit  ← '{' (PropDef (',' PropDef)*)? '}'
PropDef    ← IDENT (':' Expr)?
FuncLit    ← '(' Params? ')' '=>' Expr
```

## 14. Example

Two files. `app.wsp` is the entry file, so its widget is the app root and its theme is global.

**app.wsp**

```
import "./counter.wsp"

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

**counter.wsp**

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

What the compiler does with it:
- `counter.wsp` is imported by `app.wsp`, so `Counter` is exported automatically. Its helpers, local theme, styles and ids stay attached to it.
- `theme.primary` is indigo in `App` (global) and green inside `Counter` (local override). The `inc` button is green, the `title` is indigo.
- `title` and the `App` column are static except for the bound input, so most of `App` compiles to plain HTML.
- `Counter` has reactive state, so it gets HTML for the first render plus an update script for the `label` text, the `show` block and the last `text`.
- `history` is a `list<int>`, so it is wrapped in the deep proxy. `history.push(n)` updates "presses" automatically.
- `bind: name` writes the input into `name`, and the `show` block mounts "hello" as soon as it is not empty.
- Ids are renamed per file (`box` becomes something like `box_2f9a`), and the `styles` rules become CSS rules on those ids.

## 15. Compiler pipeline (Rust)

Single crate, standard library only. Suggested modules:

```
wispc/
  src/
    main.rs        CLI: build, run, fmt
    lexer.rs       scanner + INDENT/DEDENT layout pass
    token.rs
    ast.rs         enums for nodes
    parser.rs      recursive descent + Pratt
    module.rs      import graph, cycle detection, load order, tree shaking
    resolve.rs     scopes, symbol table, id table and id renaming
    types.rs       type checker, element table, property types
    reactive.rs    reactivity analysis, static vs reactive widgets
    theme.rs       global and local theme tokens, CSS variables
    codegen/       html.rs, css.rs, js.rs
    runtime/       small JS files embedded with include_str!
    diag.rs        errors with line:col and source excerpts
```

Stages:
1. **Lexer** (hand-written). Scanner, then a layout pass producing `INDENT`/`DEDENT`. Tokens carry `{kind, text, line, col}`. Strings are split into literal and interpolation parts. `#` followed by 3, 6 or 8 hex digits is a color literal.
2. **Parser.** Builds the AST for one file. Resolves nothing yet.
3. **Module loader.** Starting from the entry file, parses each imported file, builds the import graph, rejects cycles, and orders files so imports come first.
4. **Resolver.** Scopes and symbol table, each file's id table (renamed per file), the check that every `styles` rule matches an `id`, and the check that every `@` target exists.
5. **Type checker.** Expressions, returns, named-argument names and types against the element table, event clauses against elements, `bind` targets, `x`/`y` only under a `stack`, theme token types and local theme overrides against the app theme.
6. **Reactivity analysis.** Marks reactive variables, classifies each widget static or reactive, finds constant `show`/`hide` conditions, and finds which variables need the deep proxy.
7. **Code generation.** HTML, CSS and JS following the lowering rules in sections 11.4 and 12.3. Only widgets that are imported and invoked are emitted.
8. **Runner.** The command-line tool, `wisp`, has these commands:

| Command | What it does |
|---|---|
| `wisp build app.wsp` | compiles to an output folder (HTML, CSS, JS) |
| `wisp run app.wsp` | builds, serves locally with a minimal server built on the standard library, and rebuilds when files change |
| `wisp check app.wsp` | type-checks only, fast, for editor integration |
| `wisp fmt app.wsp` | formats the source |
| `wisp new myapp` | creates a starter project |

The Rust crate is called `wispc`. Source files use the extension `.wsp`.

### Lexer layout rules

- Keep an indentation stack starting at `[0]` and a bracket-depth counter.
- While bracket depth is above zero, discard newlines and indentation.
- Skip blank and comment-only lines before comparing indentation.
- A deeper level pushes and emits `INDENT`. A shallower level pops and emits one `DEDENT` per level. A level not on the stack is an error.
- At end of file, emit a final `NEWLINE`, the remaining `DEDENT`s, then `EOF`.
- A tab character is an error with a clear message.

## 16. Milestones

**Week 1.** Lexer, parser, and codegen for a single file with one widget that renders a static `@text "hello"`, compiled to an HTML file. A top-level `print 1 + 1` logs `2`.

**Week 2.** Widgets with `@` invocation and nesting, reactive `var`, `show`/`hide`, the four events, and `bind` on `input`. The Counter example runs as one file.

**Week 3.** Modules and imports (the module loader, automatic export, id renaming), the type checker with the element table, the `stack` element, global and local `theme` with CSS variables, the `styles` block, and the deep proxy for lists, maps and classes.

**Week 4.** Classes, a formatter, a VS Code TextMate grammar, and good error messages with source excerpts.

**Later.** A standard library, a package manager, a browser playground, widget inheritance, local-only theme tokens, `bigint`, `bind` for numeric types, and more events and layout elements.

## 17. Testing and shipping

- One small example program per feature, kept as a regression suite.
- Lexer tests for indentation edge cases: mixed dedents, blank lines, brackets spanning lines, tabs, trailing operators.
- Module tests: cycles, missing files, two files using the same id, a file with no widget or two widgets.
- Theme tests: a local override of an unknown or mistyped token, and a local theme under a dark global theme.
- Golden-file tests for generated HTML, CSS and JS.
- Tests that a purely static program emits no JavaScript.
- Document each feature with a runnable example as it lands.
- Ship a single downloadable zip with a one-line install and a `hello.wsp` that runs in two minutes.

## 18. Notes on size

Wisp's size goal depends on three rules working together: static widgets emit no JavaScript, only widgets that are imported and invoked are emitted, and the deep proxy is emitted only when a program declares a reactive list, map or class. A program that uses none of these emits plain HTML and CSS.

## 19. Decisions and interpretations

**Decided**
- Compiler host language is Rust.
- Function declarations keep parentheses.
- V1 elements: `text`, `button`, `input`, `column`, `row`, `image`, `link`, plus `stack` (added for positioning).
- Primitives: `int`, `float`, `string`, `bool` and the others in section 5.
- Events: `click`, `change`, `submit`, `hover`, and `key` (v0.5).
- v0.5 additions for the DuskWisp IDE: `textarea`, `frame` and `scroll` elements, `after`/`cancel` timers, `extern` JavaScript interop, and the `app` block with `wisp build --pwa`.
- All lowercase element names.
- Both named arguments and a `styles` block.
- Bare numbers mean pixels.
- Colors: hex and named.
- Flutter-style layout vocabulary.
- Theming in V1.
- Elements get an id, and the rules for each id live in a list at the bottom, which compiles to CSS when needed and HTML when possible.
- `@` invokes widgets, controls what is shown, widgets are declared like variables, have base properties (location, color) and nest.
- Vue-style reactivity tracking for lists and objects.
- Positioning is Flutter-style: `x`/`y` (and `right`/`bottom`) only work inside a `stack`.
- `input` supports both regular binding (`value` plus `change`) and two-way `bind`.
- A file is a module. Imports import files, and each file contains one widget. Widgets act as classes.
- Export is automatic: a widget is exported only when another file imports it. Everything else in a file is attached to its widget.
- The app has one global theme. A widget may declare a local theme that overrides it for that widget and its descendants.
- File extension is `.wsp`.
- Division: `/` is always a `float`, and `int(...)` / `float(...)` convert explicitly.
- View `for` loops match items by identity (option 3 of the matching choices).
- The command-line program is `wisp`, with the commands `build`, `run`, `check`, `fmt` and `new`.

**Interpretations to confirm**
15. A view `for` falls back to value-then-position matching for plain numbers and strings, and accepts an optional `key:` argument to override matching. Easy to cut if you want identity only.
1. Import syntax is `import "./counter.wsp"`, which binds the file's widget under its declared name, with `as` to rename. There are no braces, `from`, or `export` keyword.
2. The entry file's widget is rendered as the app root automatically. This replaces the explicit `@App` root line from v0.2.
3. Shared non-UI logic goes in a widget as `static fn`, since a widget is a class and nothing else is importable.
4. Local themes can only override existing tokens, with the same types. They cannot add new tokens.
5. A child widget inherits its parent's effective theme unless it declares its own local theme.
6. Entry-file `theme` blocks are global, and `theme` blocks in every other file are local.
7. Built-in elements also use `@` (`@text`, `@button`), so every on-screen thing is an `@` invocation.
8. Event clauses (`click`, `change`, and so on) replace the earlier rule that an indented block binds to the last function parameter.
9. "All lowercase" also applies to property names, so Flutter's `mainAxisAlignment` becomes `main_align`.
10. `padding` and `margin` take a list (`[8, 16]`) for two or four sides.
11. Ids are given with `id: name`, not `#name`, because `#bad` would be ambiguous with a hex color.
12. "Tighter code" with Vue-style tracking means full automatic tracking, including through aliases and function arguments.
13. Where a `styles` rule and an inline argument conflict, the inline argument wins.
14. Kept from the earlier defaults: relative import paths, circular imports are errors, one bundled output with unused widgets left out, no standard library and no package manager in V1.

**Open**
- Whether widgets get inheritance (`extends`) after V1.
- Whether local themes should be able to add their own tokens.
- Whether `bind` should support numeric types.

## 20. JavaScript interop (`extern`)

An `extern` block declares functions and widgets written in JavaScript. It comes after the imports:

```
extern "./host/editor.js"
  fn read_file(path: string, done: fn(string) -> void)
  widget CodeEditor(value: string, changed: fn(string) -> void)
```

- The path is a relative `.js` file inside the app's folder. `wisp build` copies it next to the page, and the page loads it as an ES module, so the page's script becomes `<script type="module">`. A module cannot load from a `file://` page, so serve the app (`wisp run` does).
- The file must export each declared name.
- **Functions** are called like any Wisp function, with the declared types. Wisp trusts the declaration: nothing is checked at runtime. Async work uses callbacks, since `fn` types exist. A callback that changes a `var` updates the page as usual.
- **Widgets** are invoked with `@`, with named or positional arguments in declaration order, and they also take base properties. Wisp gives the widget a `div` and calls `CodeEditor(el, props)` once, where `props` holds the current argument values. Whenever an argument changes, Wisp calls `update(props)` on the object it returned, if there is one. When the widget leaves the page, Wisp calls `destroy()` on that object, if there is one. Extern widgets cannot have children.
- Extern parameters cannot have default values.
- `extern` is not a keyword. It is recognised only at the start of a top-level line followed by a string.

## 21. Installable apps (`app` and `wisp build --pwa`)

The entry file may have one `app` block, after the imports and externs and before the widget:

```
app
  name: "DuskWisp"
  short_name: "Dusk"
  color: #1c1c24
  background: #1c1c24
  icons: ["icons/icon-512.png", "icons/icon.svg"]
  files: ["wispc.wasm"]
```

| Property | Type | Meaning |
|---|---|---|
| `name` | `string` | required. The app's name, also used as the page `<title>` |
| `short_name` | `string` | name under the icon (default: `name`) |
| `color` | `color` | the browser's theme color |
| `background` | `color` | the splash screen background |
| `icons` | `list<string>` | icon files. PNG sizes are read from the file, and SVG is `any` |
| `files` | `list<string>` | other files to copy and keep offline |

Every value must be written out as a literal. Paths are relative to the entry file.

`wisp build app.wsp --pwa` writes `index.html`, `manifest.webmanifest`, a service worker `sw.js`, and copies of the icons, the files and the extern `.js` files. The service worker caches all of them, so the app works offline after the first visit. Its cache name is a hash of the output, so a new build replaces the old cache. Without `--pwa`, the `app` block only sets the page title.

## 22. Browser services

Built-in functions for things a page can only do through the browser. Each one adds its runtime code to the page only when the program calls it.

| Function | Does |
|---|---|
| `save(key: string, value: T)` | stores `value` in the browser (`localStorage`), surviving reloads |
| `load(key: string, fallback: T) -> T` | reads what `save` stored, or `fallback` if nothing is stored or it cannot be read |
| `download(name: string, text: string)` | offers `text` as a file download |
| `download_zip(name: string, files: map<string,string>)` | offers the files, by path, as a `.zip` download |
| `pick_files(accept: string, done: fn(map<string,string>))` | opens the file picker and calls `done` with each chosen file's text, by name. A chosen `.zip` is expanded into its files. `accept` is a list such as `".wsp,.zip"` |
| `wisp_build(entry: string, files: map<string,string>, done: fn(string, list<Problem>))` | compiles a Wisp program given as files, and calls `done` with the page's HTML (`""` on failure) and its problems |
| `wisp_fmt(source: string, done: fn(string, list<Problem>))` | formats one file, and calls `done` with the result (`""` on failure) and its problems |

- `T` for `save` and `load` is a number, `string`, `bool`, or a list, map (with `string` keys) or nullable of those. What `load` reads is trusted to have the type of `fallback`. `load` takes the type of its `fallback` from where its result goes, so `var files: map<string,string> = load("files", {})` works.
- `Problem` is a built-in type with the fields `file`, `msg` and `note` (`string`, `note` is `""` when there is none) and `line`, `col` and `len` (`int`, counted in characters from 1). It cannot be constructed.
- `wisp_build` and `wisp_fmt` run the real compiler, built to WebAssembly from `wispc-wasm/`. They load `wispc.wasm` from next to the page (list it in the `app` block's `files`) and run it in a background worker, so a build never blocks the page.
- `string.replace(a, b)` replaces every `a` with `b`. A `$` in `b` is literal.
