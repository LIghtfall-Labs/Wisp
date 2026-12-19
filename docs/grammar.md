# Wisp grammar

This is the grammar the `wispc` parser implements. It follows section 11.1 of
`Wisp-Language-Spec.md`. Where the implementation narrows or clarifies the spec,
the note says so. The parser is hand-written recursive descent with a Pratt loop
for binary operators. This file is a reference, not a generator input.

## 1. Tokens

| Token | Form |
|---|---|
| `IDENT` | `[A-Za-z_][A-Za-z0-9_]*`, not a keyword |
| `INT` | `[0-9][0-9_]*`, `0x[0-9a-fA-F_]+` or `0b[01_]+`. `_` separates digits and cannot end the number |
| `FLOAT` | `[0-9]+ '.' [0-9]+ exponent?` or `[0-9]+ exponent`, where exponent is `[eE] [+-]? [0-9]+`; `_` allowed between digits |
| `STRING` | `"..."` or `'...'` on one line. Escapes: `\n \t \r \\ \" \' \$` and `\u{X}` with 1 to 6 hex digits. `$name` and `${expr}` interpolate. A `$` before anything else is a literal `$` |
| `COLOR` | `#` plus exactly 3, 6 or 8 hex digits |
| `NEWLINE`, `INDENT`, `DEDENT`, `EOF` | produced by the layout pass (section 2) |

Keywords:

```
widget hidden show hide else for in if while break continue return match
enum class extends super this static get set construct var let const fn
true false null is and or not import as print theme styles test assert try
```

Reserved for compile-time code in a later version (spec section 9.3), and an error
anywhere: `comptime macro quote`.

Event names (`click hover change submit key message`) are not keywords: they
start an event clause only at the start of a view line (section 6).

Operators and punctuation, longest match first:

```
**  <=  >=  ==  !=  +=  -=  *=  /=  %=  ++  --  =>  ->  <<  >>  ..
+  -  *  /  %  <  >  =  ?  :  .  ,  (  )  [  ]  {  }  @  &  |  ^
```

Every token carries a span: file, line, column (in characters, from 1), offset
(in characters, from 0) and length.

## 2. Layout (INDENT / DEDENT)

- The lexer keeps an indentation stack starting at `[0]` and a bracket depth.
- Only spaces indent. A tab anywhere outside a string or comment is an error.
- Blank lines and comment-only lines never change indentation.
- While bracket depth is above zero, newlines and indentation are ignored.
- A newline at depth zero ends the logical line (`NEWLINE`) unless:
  - the last token is a binary operator, an assignment operator, `?`, `:`, `=>`,
    `.`, `,`, or one of `and or not is in`, except a `>` or `>>` that closes a
    `<` opened on the same line (so `fn f() -> map<string,int>` ends its line); or
  - the next non-blank, non-comment line starts with `.`.
  In both cases the next line continues the current one and its indentation is
  ignored.
- At the start of a logical line, deeper indentation pushes a level and emits
  `INDENT`. Shallower indentation pops levels, one `DEDENT` each. Dedenting to a
  level that was never opened is an error.
- At end of file: `NEWLINE` (if the last line had code), one `DEDENT` per open
  level, then `EOF`.

So a block always looks like `NEWLINE INDENT item+ DEDENT`, and every simple
statement ends with its own `NEWLINE`.

## 3. Grammar (EBNF)

```
File       ← NEWLINE* Import* Extern* (App | RootLine | Theme)* TopItem* Test* Styles? EOF
               // exactly one Widget among TopItems (checked by the resolver)
Import     ← 'import' STRING ('as' IDENT)? NEWLINE       // a directory: "./ui", "../lib"
RootLine   ← '@' IDENT NEWLINE                          // at most one, entry file only
Test       ← 'test' STRING Block(Stmt)
Extern     ← 'extern' STRING NEWLINE INDENT (ExternFn | ExternWidget)+ DEDENT
ExternFn   ← 'fn' IDENT '(' Params? ')' ('->' Type)? NEWLINE
ExternWidget ← 'widget' IDENT ('(' Params? ')')? NEWLINE
App        ← 'app' NEWLINE INDENT (IDENT ':' Expr NEWLINE)+ DEDENT   // at most one
Theme      ← 'theme' IDENT? NEWLINE INDENT (IDENT ':' Expr NEWLINE)+ DEDENT
TopItem    ← Widget | FnDecl | ClassDecl | EnumDecl | ('const' | 'let') VarRest NEWLINE
           | 'print' Expr NEWLINE
Styles     ← 'styles' NEWLINE INDENT StyleRule+ DEDENT
StyleRule  ← IDENT NEWLINE INDENT (IDENT ':' Expr NEWLINE)+ DEDENT

Widget     ← 'hidden'? 'widget' IDENT ('(' Params? ')')? NEWLINE INDENT WidgetItem+ DEDENT
WidgetItem ← VarDecl NEWLINE | 'static'? FnDecl | ClassDecl | EnumDecl | ViewItem
ViewItem   ← Invoke | Show | ViewFor | Handler
Invoke     ← '@' Target Args? (NEWLINE INDENT ViewItem+ DEDENT | NEWLINE)
Target     ← 'children' | IDENT ('.' IDENT)*          // `ui.Card` names a widget of `import "./ui" as ui`
Args       ← Arg (',' Arg)*            // positional arguments first
Arg        ← (IDENT ':')? Expr
Show       ← ('show' | 'hide') Expr Block(ViewItem) ('else' Block(ViewItem))?
ViewFor    ← 'for' IDENT 'in' Expr Block(ViewItem)
Handler    ← ('click' | 'hover' | 'change' | 'submit' | 'message') IDENT? Block(Stmt)
           | 'key' (STRING | IDENT) Block(Stmt)
Block(X)   ← NEWLINE INDENT X+ DEDENT

Stmt       ← VarDecl NEWLINE | FnDecl | If | While | For | Match
           | 'return' Expr? NEWLINE | 'print' Expr NEWLINE
           | 'break' NEWLINE | 'continue' NEWLINE
           | 'assert' Expr (',' Expr)? NEWLINE
           | Expr (AssignOp Expr | '++' | '--')? NEWLINE
AssignOp   ← '=' | '+=' | '-=' | '*=' | '/=' | '%='
VarDecl    ← ('var' | 'let' | 'const') VarRest
VarRest    ← IDENT (':' Type)? ('=' Expr)?
FnDecl     ← 'fn' IDENT '(' Params? ')' ('->' Type)? Block(Stmt)
Params     ← Param (',' Param)*
Param      ← IDENT ':' Type ('=' Expr)?
Type       ← 'fn' '(' (Type (',' Type)*)? ')' '->' Type
           | IDENT ('.' IDENT)* ('<' Type (',' Type)* '>')? '?'?   // `Main.Shape`, `result<int, string>`
If         ← 'if' Expr Block(Stmt) ('else' (If | Block(Stmt)))?
While      ← 'while' Expr Block(Stmt)
For        ← 'for' IDENT 'in' Expr Block(Stmt)
Match      ← 'match' Expr NEWLINE INDENT Arm+ ('else' Block(Stmt))? DEDENT
Arm        ← Pattern (',' Pattern)* Block(Stmt)
Pattern    ← IDENT ('.' IDENT)* ('(' Bind (',' Bind)* ')')?   // a case; the last name counts
           | '-'? INT | STRING
Bind       ← IDENT | '_'

EnumDecl   ← 'enum' IDENT NEWLINE INDENT (IDENT ('(' Params ')')? NEWLINE)+ DEDENT

ClassDecl  ← 'class' IDENT ('extends' IDENT)? NEWLINE INDENT Member+ DEDENT
Member     ← 'construct' '(' Params? ')' Block(Stmt)
           | 'static'? FnDecl
           | 'get' IDENT '->' Type Block(Stmt)
           | 'set' IDENT '(' Param ')' Block(Stmt)
           | VarDecl NEWLINE

Expr       ← 'try' Expr | Binary ('?' Expr ':' Expr)?
Binary     ← Unary (BinOp Unary)*      // precedence climbing, table below
Unary      ← ('not' | '-') Unary | Postfix
Postfix    ← Primary ('(' (Expr (',' Expr)*)? ')' | '.' IDENT | '[' Expr ']')*
Primary    ← INT | FLOAT | STRING | COLOR | 'true' | 'false' | 'null'
           | 'this' | 'super' | IDENT | 'theme' '.' IDENT
           | '[' (Expr (',' Expr)* ','?)? ']'
           | '{' (IDENT (':' Expr)? (',' IDENT (':' Expr)?)* ','?)? '}'
           | '(' Params? ')' '=>' Expr
           | '(' Expr ')'
```

## 4. Operator precedence

Lowest to highest. All binary operators are left-associative except `**` and the
ternary, which are right-associative.

| Level | Operators |
|---|---|
| 0 | `try` (prefix, applies to the whole expression after it) |
| 1 | `? :` (ternary) |
| 2 | `or` |
| 3 | `and` |
| 4 | `<  <=  >  >=  ==  !=  is  in` |
| 5 | `\|` |
| 6 | `^` |
| 7 | `&` |
| 8 | `<<  >>` |
| 9 | `..` (range, gives `list<int>`) |
| 10 | `+  -` |
| 11 | `*  /  %` |
| 12 | `**` |
| 13 | unary `not`, unary `-` |
| 14 | call `()`, member `.`, index `[]` |

Following the spec grammar, unary binds tighter than `**`: `-2 ** 2` is
`(-2) ** 2`, which is `4`. Also `not a == b` is `(not a) == b`.

## 5. Scoping

- **File scope:** the widgets bound by imports (or, with `as`, the prefix), the
  widgets of the same directory that the file names, the file's own widget, and its
  `fn`, `class`, `enum`, `const` and `let` declarations. Bare enum case names
  resolve where the expected type is that enum. Functions, classes and the widget
  can be used before their declaration. `const` and `let` are visible to code that
  runs after them.
- **Widget scope** (two layers): static functions, then the instance layer with
  parameters (read-only, reactive), `var`s (reactive), `let`/`const` and instance
  functions. Static functions cannot see the instance layer.
- **Block scope:** every block (`if`, `while`, `for`, function body, event clause,
  `show` branch, view `for` body) opens a scope. Redeclaring a name in the same
  scope is an error. Shadowing an outer name is allowed.
- **Class scope:** inside methods, fields, getters and methods (including
  inherited ones) can be used without `this.`.
- **Builtins:** named colors, `int`, `float`, `int.parse`, `float.parse`,
  `string.from_code`, `ok`, `err`, `use_theme`, `after`, `cancel`, `save`, `load`, `download`,
  `download_zip`, `pick_files`, `wisp_build`, `wisp_fmt`, and the type `Problem`. Alignment names such
  as `center` resolve only where the expected type is an alignment enum.

## 6. Resolved ambiguities

1. **Lambda or parenthesised expression.** After `(`, the parser takes a lambda if
   the next tokens are `)` or `IDENT ':'`. A parenthesised expression can never
   start with `IDENT ':'`, because a ternary puts `?` before `:`.
2. **Named or positional argument.** `IDENT ':'` at the start of an argument makes
   it named. A positional ternary `a ? b : c` starts with `IDENT '?'`.
3. **Dangling `else`.** `else` binds by indentation: it must sit at the same column
   as its `if`, `show` or `hide`. It comes after that block's `DEDENT`, so there is
   only one owner.
4. **`<` in types or less-than.** Types are parsed only in type positions (after
   `:` in a declaration or parameter, and after `->`). There `<` always opens type
   arguments, and a `>>` token is split into two `>` (`map<string,list<int>>`).
   `list<int>=` lexes as `>=`, so a space is needed before `=`.
5. **`theme` as keyword and value.** `theme` at the start of a top-level line opens
   a theme block. In an expression, `theme.name` is a theme token.
6. **Unary or binary `-`.** `-` is binary in infix position and unary otherwise.
7. **Assignment or expression statement.** A statement is parsed as an expression.
   If an assignment operator follows, the expression must be a name, member or
   index.
8. **`children` and the event names** are not keywords. `@children` is a special
   invoke target. An event name starts an event clause only at the start of a
   view line, followed by a string (`key "ctrl+s"`), a parameter name or the end
   of the line. Elsewhere they are ordinary names.
9. **`if` in a view.** `if` cannot contain `@` invocations. In a widget body the
   parser rejects `if` and asks for `show`.
10. **`extern` and `app`** are not keywords, so existing names keep working. At
   the start of a top-level line, `extern` followed by a string opens an extern
   block, and `app` alone on its line opens the app block.

## 7. Implementation limits

- Nesting deeper than 200 levels (blocks or expressions) is a parse error, so
  malformed input cannot overflow the compiler's stack.
- Interpolations can nest at most 32 deep.
- Function calls take positional arguments only. Named arguments are for `@`
  invocations.
- An `@` target is a name, or a dotted name such as `ui.Card` for a widget of a
  directory imported with `as`.
