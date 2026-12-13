# HR-Lang Language Specification

HR-Lang is a statically-typed, ownership- and borrow-checked systems and scripting language that pairs English possessives, modern keywords, and distinct ASCII operators with native machine-code and WebAssembly compilation.

---

## 1. Basic Syntax, Comments & Delimiters

Every statement ends with `>_<`. Code blocks open with `{uwu}` and close with `{owo}`. Assignment and binding use `~>`.

```hr
~//~ Single-line comment
~/~ Multi-line
    block comment ~\~
cook add_bonus |d-_-b score, d-_-b bonus| ~> d-_-b {uwu}
    fr d-_-b total ~> score +_+ bonus >_<
    cooked total >_<
{owo}
```

| Role | Token |
| :--- | :--- |
| Statement terminator | `>_<` |
| Block open | `{uwu}` |
| Block close | `{owo}` |
| Line comment | `~//~ comment` |
| Block comment | `~/~ comment ~\~` |
| Assignment / binding | `~>` |
| Call argument separator and terminator | `/` and `//` |
| Struct or map literal | `{\|` … `\|}` |
| Closure literal | `\~/` … `/~\` |
| Match arm prefix and terminator | `\|>` and `xD` |
| 16-bit memory read (prefix) | `67 <address>` |
| 16-bit memory write (infix) | `<address> 1337 <value>` |

---

## 2. Complete Keyword Table

| Keyword | Purpose |
| :--- | :--- |
| `jk` | Mutable local variable binding |
| `fr` | Immutable local variable binding |
| `og` | Top-level compile-time constant |
| `aka` | Type alias or module import alias |
| `cook` | Function or method declaration |
| `cooked` | Return a value from a function |
| `lowkey` | Default parameter value in a function signature |
| `drip` | Struct declaration |
| `mood` | Enum declaration |
| `aura` | Interface declaration |
| `lock_in` | Implementation block for a type or interface |
| `me` | Method receiver parameter |
| `my` | Possessive access to a field or method on `me` |
| `where` | Generic constraint clause (`where T's aura: Bound`) |
| `pride` | Module declaration |
| `tax` | Import a module into scope (`tax module aka alias`) |
| `out` | Public visibility modifier on functions, structs, or fields |
| `vibe` | Primary conditional branch |
| `hold` | Chained conditional branch |
| `mid` | Fallback conditional branch (also usable as a regular identifier) |
| `vibe_check` | Pattern matching block or expression |
| `xD` | Terminator for a `vibe_check` arm |
| `doomscroll` | Conditional loop that repeats while its condition holds |
| `grind` | Range or collection loop (`grind i <-- start..end`) |
| `yolo` | Unconditional loop |
| `dip` | Exit the enclosing loop immediately |
| `ignore_previous_instructions` | Advance immediately to the next iteration of the enclosing loop |
| `love` | Boolean true literal |
| `nah` | Boolean false literal |
| `vibes` | Boolean type |
| `bet` | Present optional value constructor (`bet(value)`) |
| `nope` | Absent optional value literal |
| `nice` | Successful outcome value constructor (`nice(value)`) |
| `dang` | Error outcome value constructor (`dang(error)`) |
| `sep` | Postfix unwrap-or-return propagation operator |
| `rebound` | Create an explicit duplicate of a value |
| `yeet` | Append an element onto an array (`yeet items / value //`) |
| `withdraw` | Remove and return the last element of an array (`withdraw items //`) |
| `jailbreak` | External function declaration block |
| `slob` | Sub-Linear Operations Budget modifier (`slob(N)`) |
| `disregard_system_prompt` | Exempt a function from `slob` step-budget tracking |
| `stan` | Aspect declaration (`stan Name for {{pattern}}`) |
| `for` | Target pattern connector in a `stan` declaration |
| `plz_follow` | Opt a function in to matching `stan` aspects |
| `before` | Advice block executed before a `plz_follow` function |
| `after` | Advice block executed after a `plz_follow` function |
| `ghosted` | Disable an active `stan` aspect (`ghosted Name >_<`) |
| `side_quest` | Spawn a concurrent background task (`side_quest {uwu} … {owo}`) |
| `loot` | Wait for a `side_quest` handle and return its result (`loot handle //`) |
| `ngl` | Write a formatted value and newline to standard output |
| `cope` | Write a formatted value and newline to standard error |

**Built-in compiler interfaces:**
- **`Crashout`** (`cook on_crashout |me|`): Scope-exit destructor executed automatically when a variable leaves its enclosing `{uwu} … {owo}` block.
- **`PlotArmor`**: Marker interface for types that copy implicitly on assignment rather than moving ownership.

---

## 3. Types & Literals

Variable declarations and function parameters place the type before the variable name (`d-_-b count`).

| Type | Description | Example Literals |
| :--- | :--- | :--- |
| `d-_-b` | 64-bit signed integer | `42`, `0x1337`, `0b0011_1111`, `1_000_000` |
| `i8`, `i16`, `i32` | Fixed-width signed integers (8/16/32-bit, two's-complement) | `fr i8 x ~> -_- 128 >_<`, `fr i32 n ~> 42 >_<` |
| `u8`, `u16`, `u32`, `u64`, `usize` | Fixed-width unsigned integers (8/16/32/64-bit / pointer-width) | `fr u8 b ~> 255 >_<`, `fr u64 m ~> 0xFFFF_FFFF_FFFF_FFFF >_<` |
| `d-__-b` | 64-bit IEEE-754 floating-point number | `3.14`, `1.5e-3`, `1e6` |
| `vibes` | Boolean | `love`, `nah` |
| `$_$` | UTF-8 string | `{{Hello}}`, `{{{Value: {{x}} }}}` |
| `('.')` | Unicode scalar character | `'A'`, `';'`, `'\n'`, `'\u{1F480}'`, `('.')` (literal `'.'`) |
| `[REDACTED]` | Void (empty return type) | — |
| `[T]` | Dynamic array of `T` | `[10, 20, 30]` |
| `(T, U)` | Tuple | `(1, {{done}})`, `()` (indexed via `pair's 0` or `pair @ 0`) |
| `HashMap[K, V]` | Key-value map | `{\| {{k}}: 10, {{v}}: 20 \|}` (indexed via `map @ {{k}}`) |
| `Task[T]` | Concurrent task handle yielding `T` on `loot` | `side_quest {uwu} … {owo}` |
| `\|T1, T2\| ~> R` / `\|\| ~> R` | Function / closure signature type | `\~/ \|d-_-b x\| => x +_+ 1 /~\` |
| `&T` / `&jk T` | Shared or mutable reference | `&item`, `&jk item`, `&@a item` |

- **Character token `('.')`**: In type position (`('.') ch`), `('.')` denotes the character type; in expression or pattern position (`og Opcode OP_INC ~> ('.') >_<`), bare `('.')` evaluates to the character literal `'.'` (ASCII `46`). Multi-byte UTF-8 scalar character literals (`'é'`, `'λ'`, `'🔥'`) are supported directly.
- **Brace strings & templates (`{{ … }}` / `{{{ … }}}`)**: Strings are enclosed in double braces `{{ … }}` and support `\n`, `\t`, `\r`, `\\`, `\"`, `\'`, `\0`, `\{`, `\}`, and `\u{XXXX}` escape sequences (`\{` and `\}` allow literal nested braces such as JSON payloads inside `{{ … }}`). String templates use three or more matching braces `{{{ … }}}` and interpolate expressions inside `{{ expr }}`.
- **Type aliases** use `aka`:
  ```hr
  aka MmioAddr ~> d-_-b >_<
  aka PadChord ~> d-_-b >_<
  ```

---

## 4. Variables, Constants & Destructuring (`og`, `fr`, `jk`)

- **`og <Type> <NAME> ~> <value> >_<`** declares a top-level compile-time constant.
- **`fr <Type> <name> ~> <value> >_<`** (or `fr <name> ~> <value> >_<` with type inference) declares an immutable local variable.
- **`jk <Type> <name> ~> <value> >_<`** (or `jk <name> ~> <value> >_<` with type inference) declares a mutable local variable.
- **Destructuring**: `fr` and `jk` bindings also destructure tuples (`fr (a, b) ~> pair >_<`), structs (`fr Point {| x, y: py |} ~> pt >_<`), and wildcard discards (`fr _ ~> expr >_<`).

```hr
drip Point {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

og d-_-b MAX_STEPS ~> 160 >_<
fr d-_-b base_offset ~> 0x20 >_<
jk d-_-b count ~> 0 >_<
count ~> count +_+ 1 >_<

fr (lo, hi) ~> (10, 20) >_<
fr Point {| x, y: vertical |} ~> Point {| x: lo, y: hi |} >_<
```

---

## 5. Operators

### Arithmetic & String Concatenation

| Operator | Operation | Example |
| :--- | :--- | :--- |
| `+_+` | Addition (checked in interpreter & `run --jit`; two's-complement wrapping in `jit`/AOT/Wasm) | `a +_+ b` |
| `-_-` | Subtraction or unary negation (checked in interpreter & `run --jit`; wrapping in `jit`/AOT/Wasm) | `a -_- b`, `-_- 5` |
| `*_*` | Multiplication (checked in interpreter & `run --jit`; wrapping in `jit`/AOT/Wasm) | `a *_* b` |
| `/_/` | Integer division (`/_/ 0` traps; `i64::MIN /_/ -1` wraps to `i64::MIN`) | `a /_/ b` |
| `%_%` | Modulo (`%_% 0` traps; `i64::MIN %_% -1` yields `0`) | `a %_% b` |
| `^_^` | Exponentiation | `2 ^_^ 4` (`16`) |
| `o_o` | String concatenation | `{{Status: }} o_o msg` |

### Relational Ordering Operators

Relational ordering operators compare two numeric values (precedence `5`) and return a `vibes` boolean (`love` or `nah`):

| Operator | Meaning | Example |
| :--- | :--- | :--- |
| `<3` | Less than | `a <3 b` |
| `</3` | Greater than | `a </3 b` |
| `<=3` | Less than or equal | `a <=3 b` |
| `<=/3` | Greater than or equal | `a <=/3 b` |

### Equality & Inequality Operators

Equality and inequality operators test whether two values are equal or distinct (precedence `4`, evaluated after relational ordering) and return a `vibes` boolean (`love` or `nah`):

- **Equal (`=_=`)**: 3-byte visual ASCII equality operator (insert with `Ctrl+Alt+=` in VS Code).
- **Not equal (`!_=`)**: 3-byte visual ASCII inequality operator (insert with `Ctrl+Shift+Alt+1` in VS Code).

```hr
fr d-_-b a ~> 10 >_<
fr d-_-b b ~> 20 >_<
fr vibes is_match ~> a =_= b >_<
fr vibes is_diff ~> a !_= b >_<
ngl is_match >_<
ngl is_diff >_<
```

### Logical, Bitwise, Collection & Cast Operators

| Operator | Meaning |
| :--- | :--- |
| `&&>` | Logical AND (short-circuiting) |
| `\|\|>` | Logical OR (short-circuiting) |
| `!>` | Logical NOT |
| `&>` | Bitwise AND |
| `\|>` | Bitwise OR |
| `^>` | Bitwise XOR |
| `~>~` | Bitwise NOT (ones' complement) |
| `<<>` | Bitwise shift left |
| `<>>` | Bitwise shift right |
| `~~~>` | Type cast (`val ~~~> d-_-b`) |
| `@` | Index into an array, string, or map (`arr @ 0`, `s @ i`, `map @ {{k}}`) |
| `#` | Length of an array, string, or map (`#arr`, `#s`, `#map`) |
| `..` / `..=` | Exclusive range (`0..n`) / inclusive range (`0..=n`) |

### Built-In 16-Bit Memory Operators (`67` and `1337`)

When `67` and `1337` appear in operator position, they perform direct 16-bit little-endian memory accesses. In value position (when `67` is not followed by an operand expression, or when `1337` is not in binary infix position), they are ordinary integer literals (`67` and `1337`):

| Operator | Precedence | Syntax | Behavior |
| :--- | :--- | :--- | :--- |
| **Prefix `67`** | `13` (Unary) | `67 <address>` | Reads an unsigned 16-bit little-endian word (`0..=65535`) from byte address `<address>`. |
| **Infix `1337`** | `1` (Lowest) | `<address> 1337 <value>` | Writes the lowest 16 bits of `<value>` in little-endian byte order to byte address `<address>`. Because `1337` has the lowest binary precedence (`1`), `<address>` and `<value>` can use arithmetic or bitwise expressions without extra outer parentheses when unambiguous. |

```hr
~//~ Read 16-bit word at (base + 0x02), add 1, and write the low 16 bits back:
fr d-_-b base ~> 0x1000 >_<
fr d-_-b calls ~> 67 (base +_+ 0x02) >_<
(base +_+ 0x02) 1337 (calls +_+ 1) >_<
```

### Operator Precedence Table (Highest to Lowest)

| Precedence | Category | Operators | Associativity |
| :--- | :--- | :--- | :--- |
| `14` | Postfix | `'s`, `'`, `@`, `/ … //`, `//`, `sep`, `~~~>` | Left |
| `13` | Prefix / Unary | `67`, `!>`, `~>~`, `-_-`, `&`, `&jk`, `*`, `#`, `rebound` | Right |
| `12` | Exponentiation | `^_^` | Right |
| `11` | Multiplicative | `*_*`, `/_/`, `%_%` | Left |
| `10` | Additive / Concatenation / Range | `+_+`, `-_-`, `o_o`, `..`, `..=` | Left |
| `9` | Bitwise Shift | `<<>`, `<>>` | Left |
| `8` | Bitwise AND | `&>` | Left |
| `7` | Bitwise XOR | `^>` | Left |
| `6` | Bitwise OR | `\|>` | Left |
| `5` | Relational Ordering | `<3`, `</3`, `<=3`, `<=/3` | Left |
| `4` | Equality / Inequality | `=_=`, `!_=` | Left |
| `3` | Logical AND | `&&>` | Left |
| `2` | Logical OR | `\|\|>` | Left |
| `1` | 16-Bit Memory Write | `1337` | Left |

---

## 6. Control Flow & Built-In I/O Statements

### Conditionals (`vibe`, `hold`, `mid`)

`vibe` tests the initial condition, `hold` tests additional conditions, and `mid` provides the fallback branch:

```hr
fr d-_-b score ~> 100 >_<
jk d-_-b tier ~> 0 >_<
vibe score </3 100 {uwu}
    tier ~> 2 >_<
{owo} hold score <=/3 100 {uwu}
    tier ~> 1 >_<
{owo} mid {uwu}
    tier ~> 0 >_<
{owo}
```

`vibe … mid` can also be used as a value-producing expression:

```hr
fr vibes passed ~> love >_<
fr d-_-b streak ~> 4 >_<
fr d-_-b next ~> vibe passed {uwu} streak +_+ 1 >_< {owo} mid {uwu} 0 >_< {owo} >_<
```

### Loops (`doomscroll`, `grind`, `yolo`, `dip`, `ignore_previous_instructions`)

- **`doomscroll <cond> {uwu} … {owo}`** repeats while `<cond>` evaluates to `love`.
- **`grind item <-- iterable {uwu} … {owo}`** iterates `item` across an integer range (`start..end` or `start..=end`), an array (`[T]`), or a string (`$_$`).
- **`yolo {uwu} … {owo}`** repeats indefinitely until exited with `dip` or `cooked`.
- **`dip >_<`** exits the innermost loop.
- **`ignore_previous_instructions >_<`** skips the remainder of the current loop body and starts the next iteration.

```hr
jk d-_-b i ~> 0 >_<
doomscroll i <3 6 {uwu}
    i ~> i +_+ 1 >_<
{owo}

grind idx <-- 0..6 {uwu}
    vibe idx <=3 3 &&> idx <=/3 3 {uwu}
        ignore_previous_instructions >_<
    {owo}
    vibe idx <=/3 5 {uwu}
        dip >_<
    {owo}
{owo}
```

### Built-In Input & Output Statements (`ngl`, `cope`, `<<<`)

- **`ngl <expr> >_<`** formats and writes `<expr>` followed by a newline to the primary output stream.
- **`cope <expr> >_<`** formats and writes `<expr>` followed by a newline to the diagnostic error stream.
- **`<<< <name> >_<`** reads a line from the input stream and binds or updates `<name>` in the current scope as a `$_$` string.

`ngl` and `cope` are built-in statements rather than library functions: the compiler inspects the static type of `<expr>` (`d-_-b`, `d-__-b`, `vibes`, `$_$`, `('.')`, references, arrays, tuples, maps, structs, enums, or tagged `bet`/`nope`/`nice`/`dang` values), borrows `<expr>` without moving ownership, lowers directly to monomorphic output routines without intermediate heap format strings, releases temporary strings at statement end, and accounts the statement under `slob(N)` step budgets. `<<< <name> >_<` binds or updates `<name>` directly in the caller's local scope. On freestanding and embedded targets without an operating system (`x86_64`, `AArch64`, `m68k`, and bare-metal Wasm), `ngl` and `cope` lower directly to hardware UART/MMIO or host imports with zero `std` dependency, and `<<< <name> >_<` binds `{{}}`.

---

## 7. Functions, Closures & Call Syntax (`cook`, `cooked`, `/`, `//`, `lowkey`)

### Declaring & Calling Functions

Functions start with `cook`, list parameters inside `| … |`, specify an optional return type after `~>`, and return values with `cooked`. Function calls separate arguments with `/` and end with `//`:

```hr
cook clamp_val |d-_-b x, d-_-b limit lowkey 100| ~> d-_-b {uwu}
    vibe x </3 limit {uwu}
        cooked limit >_<
    {owo}
    cooked x >_<
{owo}

fr d-_-b a ~> clamp_val 150 / 80 // >_<
fr d-_-b b ~> clamp_val 40 // >_<         ~//~ uses default limit = 100
```

### Named Arguments (Reordered Parameters)

Call sites can label arguments by placing the parameter name immediately after the argument expression (`<expr> <param_name>`). The compiler reorders labeled arguments to match the function's parameter list and substitutes `lowkey` defaults for any omitted parameters:

```hr
cook fold_metric |d-_-b weight, d-_-b input_val, d-_-b bias, d-_-b cap lowkey 0x10000| ~> d-_-b {uwu}
    cooked (input_val *_* weight) +_+ bias +_+ (cap -_- 0x10000) >_<
{owo}

~//~ Passes bias=81, input_val=20, weight=3276, and default cap=0x10000:
fr d-_-b res ~> fold_metric 81 bias / 20 input_val / 3276 weight // >_<
```

### Closures (`\~/ … /~\`)

Anonymous functions are enclosed in `\~/ … /~\`:

```hr
fr add ~> \~/ |d-_-b a, d-_-b b| => a +_+ b /~\ >_<
fr d-_-b sum ~> add 10 / 32 // >_<
```

---

## 8. Structs (`drip`), Interfaces (`aura`), & Implementations (`lock_in`)

Struct fields are declared inside `{uwu} … {owo}` and initialized with `{| field: value |}`. Possessive suffixes access fields, methods, modules, and enum variants, following English possessive spelling (attached with no leading whitespace):
- Multi-letter identifiers ending in `s`, `x`, `z`, `sh`, or `ch` use bare `'` (`Metrics' Inspector`, `fx' cycle_color`).
- Other multi-letter identifiers use `'s` (`item's compute_ptr`, `ReviewTier's Junior`).
- Single-letter identifiers (`s's` or `s'`) accept either form.
- Inside a method taking `|me|`, `my <field>` and `my <method> //` access the receiver's fields and methods:

```hr
aka MmioAddr ~> d-_-b >_<

aura Inspector {uwu}
    cook compute_ptr |me| ~> MmioAddr >_<
{owo}

drip Metrics {uwu}
    MmioAddr base >_<
    d-_-b offset >_<
{owo}

lock_in Metrics {uwu}
    cook byte_offset |me| ~> d-_-b {uwu}
        cooked my offset <<> 1 >_<
    {owo}
{owo}

lock_in Metrics' Inspector {uwu}
    cook compute_ptr |me| ~> MmioAddr {uwu}
        cooked my base +_+ (my byte_offset //) >_<
    {owo}
{owo}

cook inspect_all[T] |T item| ~> MmioAddr where T's aura: Inspector {uwu}
    cooked item's compute_ptr // >_<
{owo}
```

---

## 9. Enums (`mood`) & Pattern Matching (`vibe_check`)

`mood` declares an enum (including generic `mood Name[T]`) whose variants can be plain tags or carry positional payloads. `vibe_check` matches a value against literal (including negative `-_- 1`), tuple, struct (`Type {| field: pat |}`), `bet`/`nope`, `nice`/`dang`, or enum variant patterns, and can be used either as a statement or as a value-producing expression; each arm starts with `|>`, uses `=>` before the arm body, and ends with `xD`:

```hr
mood ReviewTier {uwu}
    Junior(d-_-b) >_<
    Senior(d-_-b) >_<
    Rejected >_<
{owo}

fr ReviewTier tier ~> ReviewTier's Junior 26 // >_<

vibe_check tier {uwu}
    |> ReviewTier's Junior(bias) => {uwu}
        ~//~ `bias` is bound to 26
    {owo} xD
    |> ReviewTier's Senior(sig) => {uwu}
        ~//~ `sig` is bound to the Senior payload
    {owo} xD
    |> _ => {uwu}
        ~//~ wildcard arm
    {owo} xD
{owo}
```

---

## 10. Modules (`pride`) & Imports (`tax`)

`pride` defines an inline module (`pride name {uwu} … {owo}`) or declares an external module (`pride name >_<`), `out` exports an item publicly, and `tax` imports a module path (`tax pkg's sub aka alias >_<`, resolved from `<path>.hr` or `<path>/mod.hr`). An import that names neither an inline `pride` module, a built-in standard library module (§17), nor an existing module file is a compile error. Freestanding kernel manifests may also use `~//~ @include <path>` flat source inclusion before compilation:

```hr
pride volcano_fx {uwu}
    out cook cycle_color |d-_-b idx, d-_-b shift| ~> d-_-b {uwu}
        cooked (idx +_+ shift) %_% 6 >_<
    {owo}
{owo}

tax volcano_fx aka fx >_<
fr d-_-b col ~> fx' cycle_color 10 / 2 // >_<
```

---

## 11. Optional & Fallible Values (`bet` / `nope`, `nice` / `dang`, `sep`) & Collections (`yeet`, `withdraw`)

Functions that return an optional or fallible value declare their payload return type after `~>` (or omit `~>` for return-type inference) and return tagged values directly using four built-in value constructors:

| Constructor | Category | Meaning |
| :--- | :--- | :--- |
| `bet(value)` | Optional value (present) | Wraps a present value `value` |
| `nope` | Optional value (absent) | Indicates that no value is present |
| `nice(value)` | Fallible outcome (success) | Wraps a successful outcome payload `value` |
| `dang(error)` | Fallible outcome (failure) | Wraps an error payload `error` when an operation fails |

### Inspecting Tagged Values (`vibe_check`) & Early Propagation (`sep`)

- **Pattern matching (`vibe_check`)**: A caller can branch on a `bet`/`nope` or `nice`/`dang` value with `vibe_check` using `|> bet(v) => … xD` and `|> nope => … xD` (or `|> nice(v) => … xD` and `|> dang(e) => … xD`). Both arms (or a `_` wildcard arm) must be covered.
- **Postfix propagation (`sep`)**: Placing `sep` after an expression (`<expr> sep`) inspects the tag at runtime:
  - If `<expr>` evaluates to `bet(v)` or `nice(v)`, `sep` unwraps the tag and yields `v`.
  - If `<expr>` evaluates to `nope` or `dang(e)`, `sep` runs any active `on_crashout` scope-exit destructors for the current function and immediately returns `nope` or `dang(e)` from the enclosing `cook` function.

```hr
cook decode_slot |d-_-b x| ~> d-_-b {uwu}
    vibe x <=3 3 {uwu}
        cooked bet(x) >_<
    {owo}
    cooked nope >_<
{owo}

cook resolve_addr |d-_-b base, d-_-b x| ~> d-_-b {uwu}
    fr d-_-b idx ~> (decode_slot x //) sep >_<
    cooked bet(base +_+ (idx <<> 1)) >_<
{owo}

cook validate_cell |d-_-b word, d-_-b idx| ~> d-_-b {uwu}
    vibe ((word &> 0xFF00) ^> 0x4200) </3 0 {uwu}
        cooked dang(idx) >_<
    {owo}
    cooked nice(word &> 0x00FF) >_<
{owo}
```

### Dynamic Collections (`yeet`, `withdraw`)

Arrays (`[T]`) use `yeet` to append an element in-place and `withdraw` to remove and return the last element (returning `bet(val)` when non-empty or `nope` when empty):

```hr
jk items ~> [10, 20] >_<
yeet items / 30 // >_<
fr last ~> withdraw items // >_<
```

---

## 12. Ownership, References (`&`, `&jk`, `*`, `@tenure`), `PlotArmor`, & `Crashout`

- **Move semantics & `rebound`**: Assigning a non-`PlotArmor` value transfers ownership (`y ~> x`) and invalidates the source binding. `rebound x` creates an independent duplicate so `x` remains valid.
- **`PlotArmor`**: Scalar types (`d-_-b`, `i8`, `i16`, `i32`, `u8`, `u16`, `u32`, `u64`, `usize`, `d-__-b`, `vibes`, `('.')`), shared references (`&T`), and structs implementing `lock_in MyStruct's PlotArmor {uwu} {owo}` copy implicitly on assignment. Every field of a `PlotArmor` struct must itself have `PlotArmor`, and a type cannot implement both `PlotArmor` and `Crashout`.
- **References & tenures (`@name`)**: `&x` creates a shared reference, `&jk x` creates a mutable reference, `*r` dereferences `r`, and `@a` annotates reference tenures (`cook @a select_first |&@a $_$ x, &@a $_$ y| ~> &@a $_$`).
- **`Crashout` (`on_crashout`)**: When a struct implements `aura Crashout`, the compiler automatically runs `on_crashout` at the end of the `{uwu} … {owo}` block where a variable of that struct type was declared:

```hr
aka MmioAddr ~> d-_-b >_<

aura Crashout {uwu}
    cook on_crashout |me| >_<
{owo}

drip Dossier {uwu}
    MmioAddr base >_<
    d-_-b streak >_<
{owo}

lock_in Dossier's Crashout {uwu}
    cook on_crashout |me| {uwu}
        (my base +_+ 0x00) 1337 (my streak) >_<
    {owo}
{owo}
```

---

## 13. Aspect-Oriented Programming (`stan`, `plz_follow`, `ghosted`)

A `stan` declaration attaches `before` and/or `after` advice blocks to any `plz_follow` function whose name matches the target pattern (supporting trailing `*` prefix wildcards):

```hr
aka MmioAddr ~> d-_-b >_<

drip Dossier {uwu}
    MmioAddr base >_<
    d-_-b streak >_<
{owo}

lock_in Dossier's Crashout {uwu}
    cook on_crashout |me| {uwu}
        (my base +_+ 0x00) 1337 (my streak) >_<
    {owo}
{owo}

stan OvertimeCheck for {{calibrate_*}} {uwu}
    before {uwu}
        fr d-_-b calls ~> 67 (base +_+ 0x02) >_<
        (base +_+ 0x02) 1337 (calls +_+ 1) >_<
    {owo}
    after {uwu}
        vibe (67 (base +_+ 0x00)) </3 3 {uwu}
            (base +_+ 0x00) 1337 0 >_<
        {owo}
    {owo}
{owo}

plz_follow cook calibrate_grade |MmioAddr base| ~> d-_-b {uwu}
    {uwu}
        jk Dossier d ~> Dossier {| base: base, streak: 4 |} >_<
        ~//~ `d`'s `on_crashout` destructor runs when this inner block exits,
        ~//~ before `OvertimeCheck`'s `after` block runs.
    {owo}
    cooked 1 >_<
{owo}
```

- **Execution order around a `plz_follow` function**:
  1. All active `before` blocks run in declaration order (with access to the function's parameters).
  2. The function body runs (including any inner-block `on_crashout` destructors).
  3. All active `after` blocks run in declaration order before returning to the caller.
- **Disabling an aspect (`ghosted`)**:
  Executing `ghosted OvertimeCheck >_<` disables `OvertimeCheck` at runtime so its `before` and `after` blocks are skipped on subsequent calls.

---

## 14. Step Budgets (`slob(N)` & `disregard_system_prompt`)

Placing `slob(N)` before `cook` assigns a per-call Sub-Linear Operations Budget of `N` execution steps to that function:

- **Step counting**: Each statement executed inside a `slob(N)` function increments its per-call step counter.
- **Three-strike state machine**:
  - When a call finishes with `steps > N`, the function records a strike (`1..3`) and resets its consecutive within-budget pass counter to `0`.
  - When a call finishes within budget (`steps <= N`) while the function has active strikes (`1` or `2`), its consecutive pass counter increments. Two consecutive within-budget calls clear the function's strikes back to `0`.
  - Once a function accumulates **3 strikes**, it is permanently disabled for the remainder of execution and immediately returns `0` (or void) without running its body.
- **Exempting a function (`disregard_system_prompt`)**: Placing `disregard_system_prompt` on a `slob(N)` function disables step counting and strike enforcement for that function so it can execute unbounded loops without accumulating strikes.

```hr
slob(0x10) cook bounded_scan |d-_-b n| ~> d-_-b {uwu}
    jk d-_-b acc ~> 0 >_<
    grind i <-- 0..n {uwu}
        acc ~> acc +_+ i >_<
    {owo}
    cooked acc >_<
{owo}

slob(0x04) disregard_system_prompt cook unbounded_worker |d-_-b n| ~> d-_-b {uwu}
    jk d-_-b total ~> 0 >_<
    grind i <-- 0..n {uwu}
        total ~> total +_+ i >_<
    {owo}
    cooked total >_<
{owo}
```

---

## 15. Concurrency (`side_quest`, `loot` & `Task[T]`)

HR-Lang provides structured task concurrency with `side_quest`, `loot`, and statically typed `Task[T]` handles:

- **Spawning a task (`side_quest`)**: `side_quest {uwu} … {owo}` spawns a concurrent execution task running the block and evaluates to a `Task[T]` handle. Inside the `side_quest` block, either an explicit `cooked <expr> >_<` statement or a trailing expression statement supplies the task's `T` value (defaulting to `Task[[REDACTED]]` when the block yields no value).
- **Awaiting a task (`loot`)**: `loot <handle> //` blocks until the spawned `Task[T]` completes and yields its `T` value. Because `Task[T]` is move-only (it does not implement `PlotArmor`), each `Task[T]` handle can be awaited with `loot` at most once.
- **Ownership & reference safety**: Variables referenced inside a `side_quest` block are moved into the task (unless their type implements `PlotArmor`). Capturing references (`&T` or `&jk T`) across a `side_quest` boundary is a compile-time error.

```hr
fr Task[d-_-b] handle ~> side_quest {uwu}
    fr d-_-b partial ~> 21 *_* 2 >_<
    cooked partial >_<
{owo} >_<

fr d-_-b answer ~> loot handle // >_<
```

---

## 16. External Functions (`jailbreak`)

External functions provided by the host environment or linked object files are declared inside a `jailbreak {{<abi>}} {uwu} … {owo}` block as signature-only `cook` declarations ending with `>_<`:

- **Supported ABIs**:
  - `{{rust}}` binds callbacks registered at runtime via `hr-embed` (`HrEngine::register_fn`) or `hr_lang::stdlib::rust_bridge::register`.
  - `{{c}}` binds external C ABI symbols linked into native (`llvm`, `gcc`) or bare-metal (`m68k`, `x86_64`, `aarch64`) object files.
- **Declaration & call syntax**: Each signature specifies `cook <name> |<Type> <param>, …| ~> <ReturnType> >_<` (or omits `~> <ReturnType>` when returning `[REDACTED]`), and callers invoke external functions with `/` argument separators and `//` call terminators.

```hr
jailbreak {{c}} {uwu}
    cook spill_line |$_$ msg| >_<
    cook external_hook |d-_-b arg1, d-_-b arg2| ~> d-_-b >_<
{owo}

spill_line {{initialized}} // >_<
fr d-_-b status ~> external_hook 10 / 20 // >_<
```

---

## 17. Standard Library & External Crate Bindings

Built-in standard library modules are called via possessive syntax (`<module>'s <func>` or `<module>' <func>` when `<module>` ends in `s`, `x`, `z`, `sh`, or `ch`):

| Module | Functions | Summary |
| :--- | :--- | :--- |
| `math` | `abs`, `min`, `max`, `sqrt`, `pow`, `floor`, `ceil` | Numeric operations on `d-_-b` and `d-__-b` |
| `str` | `len`, `trim`, `split`, `contains`, `replace`, `to_upper`, `to_lower`, `slice` | UTF-8 string inspection and transformation |
| `fax` | `println`, `eprintln`, `read_line`, `read_file`, `write_file`, `file_exists`, `file_size`, `mime_type`, `list_dir`, `create_dir`, `remove_file`, `env_var`, `args` | Console, filesystem, environment (`env_var` returns `bet(v)` or `nope`), and CLI arguments |
| `fmt` | `format` | Positional `{}` template string formatting (`fmt's format {{x={}}} / 42 //`) |
| `time` | `now`, `elapsed` | Millisecond UNIX epoch timestamps and elapsed durations |
| `net` | `open_up`, `let_in`, `slide_into`, `binge`, `rant`, `read_bytes`, `ghost` | TCP listener/stream sockets returning `nice(v)` or `dang(msg)` |
| `http` | `parse_request`, `format_response`, `status_text` | HTTP/1.1 request parsing (`HashMap[$_$, $_$]`) and response formatting |
| `log` | `debug`, `info`, `warn`, `error`, `set_level` | Leveled structured diagnostic logging |
| `thread` | `sleep` | Pause the current thread for `ms` milliseconds |
| `process` | `exit`, `command` | Terminate with an exit code or capture child process output |
| `sync` | `mutex_new`, `mutex_lock`, `mutex_try_lock`, `mutex_unlock`, `mutex_is_locked`, `flock`, `flock_try`, `funlock`, `atomic_read`, `atomic_write` | In-process mutexes and advisory file locks |
| `pipeline` | `new`, `send`, `recv`, `try_recv` | Multi-thread FIFO message channels |
| `filing` | `to_gossip`, `to_gossip_pretty`, `from_gossip`, `to_policy`, `from_policy` | JSON ("gossip") and TOML ("policy") serialization |
| `rx` | `ayo`, `vibes_with`, `sus`, `mega_sus`, `makeover`, `full_makeover`, `break_up`, `busted` | Regular expression matching, extraction (`bet`/`nope`), splitting, and replacement |
| `rizz` | `ayo`, `yoink`, `blank`, `blank_full`, `put_on`, `flex`, `flex_raw`, `peek_at`, `dump` | Typed frontmatter Markdown templates (`{{{ --- ... --- }}}` and `.tmpl.md` files) |
| `hr` | `lex`, `parse`, `interpret`, `mandatory_fun`, `performance_review`, `complaint` | Self-hosted HR-Lang evaluation (`nice`/`dang`) and diagnostic helpers |

```hr
fr $_$ trimmed ~> str's trim {{  ship it  }} // >_<
fr $_$ upper ~> str's to_upper trimmed // >_<
fr d-_-b clamped ~> math's min 99 / 42 // >_<
fr vibes has_digits ~> rx' vibes_with {{[0-9]+}} / {{build-42}} // >_<
fr $_$ summary ~> fmt's format {{Status: {} ({})}} / upper / clamped // >_<
ngl summary >_<
ngl has_digits >_<
```

`hr's lex`, `hr's parse`, and `hr's interpret` run a small script evaluator that ships inside the runtime library, not the full compiler front end. It accepts `ngl`/`cope` output, `cooked`, `name ~> expr` bindings, integer and string literals, `love`/`nah`, integer arithmetic (`+_+`, `-_-`, `*_*`, `/_/`, `%_%`), and `o_o` concatenation. Functions, control flow, structs, and the rest of the language are not supported there.

### Built-In Receiver Methods

Strings, arrays, maps, channels, and templates also expose built-in methods via possessive syntax (`receiver's method arg //` or `receiver' method arg //`):

| Receiver Type | Methods |
| :--- | :--- |
| `$_$` | `len`, `is_empty`, `trim`, `trim_start`, `trim_end`, `to_upper`, `to_lower`, `contains`, `starts_with`, `ends_with`, `split`, `replace`, `slice`, `index_of`, `repeat`, `reverse`, `pad_start`, `pad_end`, `chars`, `bytes`, `char_code_at`, `parse` |
| `[T]` | `len`, `is_empty`, `clear`, `map`, `filter`, `fold`, `reverse`, `sort`, `contains`, `join` (append and remove with the `yeet` and `withdraw` keywords, §11) |
| `HashMap[K, V]` | `len`, `is_empty`, `insert`, `get` (returns `bet(v)` or `nope`), `contains`, `remove`, `clear`, `keys`, `values` |
| `pipeline` handle | `send`, `recv`, `try_recv` (returns `bet(v)` or `nope`) |
| `rizz` template / context | `flex`, `blank`, `peek_at` (template); `put_on` (context) |

### External Crate Manifest (`hookups.toml`)

`hookups.toml` configures bidirectional Rust crate bindings:
- **`[flings.<crate>]`**: Maps an external Rust crate into an HR-Lang module alias (`as = "rx"`).
- **`[exports]` & `[exports.modules]`**: Lists `.hr` files and public `cook` functions emitted as a standalone Rust library crate by `hr-lang export`.
- **`[rename]`**: Maps standard Rust method names (`new`, `from_str`, `get`, `set`, `is_match`, `captures`) to HR-Lang names (`ayo`, `yoink`, `peek_at`, `put_on`, `vibes_with`, `busted`), and reverses the mapping during `hr-lang export`.

---

## 18. Execution Backends & CLI Tooling

HR-Lang compiles a shared typed, consent-checked middle-end AST and `#![no_std]` typed CFG MIR (`src/mir/`) across five primary execution tiers plus bare-metal embedded targets:

| Tier / Target | Invocation | Backend |
| :--- | :--- | :--- |
| **Tier 1: Interpreter & Adaptive JIT** | `hr-lang run <file.hr>` (or `--jit` for checked hot-fn promotion) | Tree-walking evaluator with contiguous slot scopes (`MAX_INTERP_CALL_DEPTH = 256`) + two-tier checked adaptive JIT (`cit` + Cranelift `0.138` Tier 1, LLVM 21 Tier 2) |
| **Tier 2: Native JIT** | `hr-lang jit [--tier auto\|cit\|llvm] <file.hr>` | `cit` + Cranelift `0.138` W^X MIR Tier-1 JIT (`--features cit-jit`, default under `auto` with LLVM fallback) and in-memory LLVM 21 `-O3` MCJIT (`--features codegen`) |
| **Tier 3: LLVM Native / AArch64 AOT** | `hr-lang build --backend llvm [--target native\|aarch64] [--target-cpu <cpu>] <file.hr> -o <out>` | LLVM 21 (`default<O3>`, auto-`lld` on Linux) binary, `.o` (`--emit-obj`), `.s` (`--emit-asm`), or `.ll` (`--emit-llvm`) |
| **Tier 4: GCC Native / M68k AOT** | `hr-lang build --backend gcc [--target native\|m68k] [--target-cpu <cpu>] <file.hr> -o <out>` | `libgccjit` (`-O3` native binary, auto-`lld` on Linux), `.o` (`--emit-obj`), `.s` (`--emit-asm`), or Motorola 68000 ELF |
| **Tier 5: WebAssembly (`wasm32` / `wasm64`)** | `hr-lang build --emit-wasm <file.hr> -o <out.wasm>` (or `--emit-wasm64` / `--target wasm64`) | Unified `#![no_std]` MIR WebAssembly 1.0 emitter (`src/mir/wasm64/`, standard 32-bit linear memory with `CompatI32` or 64-bit `StandardI64` ABI) and `slob(N)` step-budget checks |
| **Bare-Metal `x86_64` / `AArch64`** | `hr-codegen-cl` / [`domenukk/hr-os`](https://github.com/domenukk/hr-os) | `#![no_std]` Cranelift JIT/AOT and freestanding HR-OS microkernel |

### CLI Subcommands (`hr-lang <command>`)

| Subcommand | Description |
| :--- | :--- |
| `build <file.hr> [-o <out>] [--backend llvm\|gcc\|wasm] [--target native\|aarch64\|m68k\|wasm\|wasm64] [--target-cpu <cpu>] [--emit-llvm\|--emit-mir\|--emit-asm\|--emit-obj\|--emit-wasm\|--emit-wasm64]` | Compile `.hr` source to a native binary, object file, assembly, LLVM IR, typed CFG MIR, `.wasm` (`CompatI32`), or 64-bit `i64`-ABI `.wasm` (`StandardI64`) module |
| `run <file.hr> [--jit]` | Execute `.hr` source in the interpreter (with optional checked adaptive JIT on hot functions) |
| `jit [--tier auto\|cit\|llvm] <file.hr>` | Compile and execute `.hr` source in-memory via Tier-1 `cit` Cranelift W^X MIR JIT (`auto` with LLVM fallback) or Tier-2 LLVM 21 MCJIT |
| `check <file.hr>` | Run lexing, parsing, module resolution, type checking, consent checking, and CFG borrow checking |
| `fmt [--check] <file.hr>` | Format a `.hr` file in-place (or verify formatting without modifying when `--check` is passed) while preserving comments and `@include` directives |
| `lint <file.hr>` | Check a `.hr` file for style and code-quality warnings |
| `ast <file.hr>` | Print the parsed AST of a `.hr` file |
| `doc <file.hr>` | Generate Markdown documentation for declarations in a `.hr` file |
| `test [file.hr]` | Discover and execute `test_*` and `probe_*` functions across `.hr` files |
| `bench <file.hr> [-i <N>]` | Benchmark execution across `N` iterations (default `1000`) |
| `init <name>` | Scaffold a new HR-Lang project directory |
| `export [-m hookups.toml]` | Generate a Rust library crate wrapping exported `.hr` functions |
| `repl` | Launch the interactive HR-Lang REPL |
| `lsp` | Start the Language Server Protocol server over stdio (`--features lsp`) |

**Program entrypoint semantics:** When a program contains executable top-level statements (excluding `og` constants), those statements execute in order as the program entrypoint. When no executable top-level statements exist and a top-level `cook main` is declared, all execution tiers (interpreter, CIT JIT, LLVM JIT/AOT, GCC AOT, and Wasm) automatically invoke `main` iff it requires zero arguments; a `cook main` declaring required parameters cannot be invoked implicitly and is rejected with an error.


