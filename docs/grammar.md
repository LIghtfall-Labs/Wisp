# Wisp grammar

This is the grammar the `wispc` parser implements. It follows section 11.1 of
`Wisp-Language-Spec.md`. Where the implementation narrows or clarifies the spec,
the note says so. The parser is hand-written recursive descent with a Pratt loop
for binary operators. This file is a reference, not a generator input.

## 1. Tokens

| Token | Form |
|---|---|
| `IDENT` | `[A-Za-z_][A-Za-z0-9_]*`, not a keyword |
| `INT` | `[0-9]+` |
| `FLOAT` | `[0-9]+ '.' [0-9]+ exponent?` or `[0-9]+ exponent`, where exponent is `[eE] [+-]? [0-9]+` |
| `STRING` | `"..."` or `'...'` on one line. Escapes: `\n \t \r \\ \" \' \$`. `$name` and `${expr}` interpolate. A `$` before anything else is a literal `$` |
| `COLOR` | `#` plus exactly 3, 6 or 8 hex digits |
| `NEWLINE`, `INDENT`, `DEDENT`, `EOF` | produced by the layout pass (section 2) |

Keywords:

```
widget show hide else for in if while return class extends super this
static get set construct var let const fn true false null is and or not
import as print theme styles click change submit hover
```

Operators and punctuation, longest match first:

```
**  <=  >=  ==  !=  +=  -=  *=  /=  %=  ++  --  =>  ->
+  -  *  /  %  <  >  =  ?  :  .  ,  (  )  [  ]  {  }  @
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
    `.`, `,`, or one of `and or not is in`; or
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
File       ← NEWLINE* Import* Extern* (Theme | App)* TopItem* Styles? EOF
               // exactly one Widget among TopItems (checked by the resolver)
Import     ← 'import' STRING ('as' IDENT)? NEWLINE
Extern     ← 'extern' STRING NEWLINE INDENT (ExternFn | ExternWidget)+ DEDENT
ExternFn   ← 'fn' IDENT '(' Params? ')' ('->' Type)? NEWLINE
ExternWidget ← 'widget' IDENT ('(' Params? ')')? NEWLINE
App        ← 'app' NEWLINE INDENT (IDENT ':' Expr NEWLINE)+ DEDENT   // at most one
Theme      ← 'theme' IDENT? NEWLINE INDENT (IDENT ':' Expr NEWLINE)+ DEDENT
TopItem    ← Widget | FnDecl | ClassDecl | ('const' | 'let') VarRest NEWLINE
           | 'print' Expr NEWLINE
Styles     ← 'styles' NEWLINE INDENT StyleRule+ DEDENT
StyleRule  ← IDENT NEWLINE INDENT (IDENT ':' Expr NEWLINE)+ DEDENT

Widget     ← 'widget' IDENT ('(' Params? ')')? NEWLINE INDENT WidgetItem+ DEDENT
WidgetItem ← VarDecl NEWLINE | 'static'? FnDecl | ViewItem
ViewItem   ← Invoke | Show | ViewFor | Handler
Invoke     ← '@' Target Args? (NEWLINE INDENT ViewItem+ DEDENT | NEWLINE)
Target     ← 'children' | IDENT
Args       ← Arg (',' Arg)*            // positional arguments first
Arg        ← (IDENT ':')? Expr
Show       ← ('show' | 'hide') Expr Block(ViewItem) ('else' Block(ViewItem))?
ViewFor    ← 'for' IDENT 'in' Expr (',' 'key' ':' Expr)? Block(ViewItem)
Handler    ← ('click' | 'hover' | 'change' | 'submit') IDENT? Block(Stmt)
           | 'key' STRING Block(Stmt)
           | 'message' IDENT? Block(Stmt)               // on a frame; not a keyword
Block(X)   ← NEWLINE INDENT X+ DEDENT

Stmt       ← VarDecl NEWLINE | FnDecl | If | While | For
           | 'return' Expr? NEWLINE | 'print' Expr NEWLINE
           | Expr (AssignOp Expr | '++' | '--')? NEWLINE
AssignOp   ← '=' | '+=' | '-=' | '*=' | '/=' | '%='
VarDecl    ← ('var' | 'let' | 'const') VarRest
VarRest    ← IDENT (':' Type)? ('=' Expr)?
FnDecl     ← 'fn' IDENT '(' Params? ')' ('->' Type)? Block(Stmt)
Params     ← Param (',' Param)*
Param      ← IDENT ':' Type ('=' Expr)?
Type       ← 'fn' '(' (Type (',' Type)*)? ')' '->' Type
           | IDENT ('<' Type (',' Type)* '>')? '?'?
If         ← 'if' Expr Block(Stmt) ('else' (If | Block(Stmt)))?
While      ← 'while' Expr Block(Stmt)
For        ← 'for' IDENT 'in' Expr Block(Stmt)

ClassDecl  ← 'class' IDENT ('extends' IDENT)? NEWLINE INDENT Member+ DEDENT
Member     ← 'construct' '(' Params? ')' Block(Stmt)
           | 'static'? FnDecl
           | 'get' IDENT '->' Type Block(Stmt)
           | 'set' IDENT '(' Param ')' Block(Stmt)
           | VarDecl NEWLINE

Expr       ← Binary ('?' Expr ':' Expr)?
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
| 1 | `? :` (ternary) |
| 2 | `or` |
| 3 | `and` |
| 4 | `<  <=  >  >=  ==  !=  is  in` |
| 5 | `+  -` |
| 6 | `*  /  %` |
| 7 | `**` |
| 8 | unary `not`, unary `-` |
| 9 | call `()`, member `.`, index `[]` |

Following the spec grammar, unary binds tighter than `**`: `-2 ** 2` is
`(-2) ** 2`, which is `4`. Also `not a == b` is `(not a) == b`.

## 5. Scoping

- **File scope:** the widgets bound by imports, the file's own widget, and its
  `fn`, `class`, `const` and `let` declarations. Functions, classes and the widget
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
- **Builtins:** named colors, `int`, `float`, `use_theme`, `after`, `cancel`, `save`, `load`, `download`,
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
   arguments. Wisp has no shift operators, so `>>` is never one token.
   `list<int>=` lexes as `>=`, so a space is needed before `=`.
5. **`theme` as keyword and value.** `theme` at the start of a top-level line opens
   a theme block. In an expression, `theme.name` is a theme token.
6. **Unary or binary `-`.** `-` is binary in infix position and unary otherwise.
7. **Assignment or expression statement.** A statement is parsed as an expression.
   If an assignment operator follows, the expression must be a name, member or
   index.
8. **`children` and `key`** are not keywords. `@children` is a special invoke
   target. `key` is recognised after `,` in a view `for`, and as an event clause
   when it starts a view line and a string follows (`key "ctrl+s"`).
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
- An `@` target is a single name. The spec's dotted targets are not supported yet.
