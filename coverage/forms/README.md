# The form list

Every kind of SQL SQLBabel is to read and write on Snowflake, Databricks, BigQuery, Postgres,
ClickHouse and DuckDB. A **form** is one thing SQL can do, such as "Round, halves away from zero" or
"Left join", however each warehouse spells it. Being on the list says what to cover. It does not say
a translation exists or is right.

## Files

- `forms.toml`: the forms, their groups in the order they are built, the reasons a feature can be
  refused for, and the approved totals.
- `features/<warehouse>.toml`: where every feature in that warehouse's syntax catalogue belongs.
  - `[listed]`: the forms a feature is part of. Column types and literals belong to `types_entry`,
    which is not a form: every form uses them.
  - `[refused]`: the reason, a key of `[refusals]` in `forms.toml`.
  - `[tested_on]`: how a listed feature is tested. Only Snowflake's file has it.
  - `[pages]`: documented Snowflake features `coverage/syntax` does not catalogue, with the page each
    was read from. Their ids start with `page.`. Once the catalogue holds one, use its id instead.
  - `[notes]`: what a feature does not cover, or when it applies.
- `requirements/<form>.toml`: what the form means on each warehouse, as the operation its SQL must be
  read as, and the types it is tested on. Written from what the real warehouses did, never from a
  reader.
- `answers/<form>/<warehouse>.json`: what that warehouse really answered.
- `progress.toml`: how far each form is, worked out from the files above and the code, and the length of its longest SQL. Nobody writes it.
- `spellings.toml`: a first spelling of a form on each warehouse. **None is proof.**

## Form fields

- `origin`: `snowflake`, `other_warehouses` (shared by two or more of the other five, or split from a
  form that was) or `one_warehouse` (built into one of the other five).
- `tested_on`:
  - `duckdb`: DuckDB can check it, and at least one saved Snowflake query passes today.
  - `duckdb_not_yet`: DuckDB should be able to check it, but nothing passes today.
  - `real`: only real warehouses can check it.
  - `match`: another warehouse has something similar that has not been shown to behave the same.
  - `undecided`: nobody has worked this out yet.

## Spelling fields

Each warehouse holds an `expression` over the table `t`, a whole `query`, or a `script` whose last
statement is the query. `rewritten` names the warehouses that needed different SQL to get the same
answer, `missing` those with no spelling yet, and `documented` those whose documentation has the form
but which have no example. `leaves_out` says what the example does not show.

Spellings ran on one small table at most, and Snowflake's have not run on Snowflake. In the first 350
forms `t` has whole numbers `i` and `j`, decimals `n` and `m`, floats `f` and `g`, texts `s`, `z`
(always NULL) and `k`, dates `d` and `e`, a timestamp `ts`, a boolean `b`, JSON `v` and an array `a`.
In the others it has `x` and `y`.

## Requirement fields

Each `[[requirement]]` is one expression over a column `a`, and usually `b`, and what it must be read
as:

- `operation`: `add`, `subtract`, `multiply`, `negate`, `absolute value`, `sign`, `round`, `whole-number divide`, `remainder`,
  `greatest`, `least`, `same value` for a sign that changes nothing, or
  an exact divide when there is none. Between whole numbers they are `add whole numbers`, `subtract whole
  numbers`, `multiply whole numbers`, `negate a whole number`, `absolute value of a whole number`
  and `round a whole number`. `sign` takes any number, and gives -1, 0 or 1. `round a PostgreSQL divide` is below.
- `operands`: which input goes first. One that is a table is an operation of its own, and one that is a
  list of two is the same operation again. `inner` in `types` is the type the warehouse gives its answer, and
  `inner_type` that type where the operation asks for a smaller one, as ClickHouse's `divideDecimal` does.
  An operation inside that one is a table too, with all its own settings, and `innermost` is the type of its answer.
- `constant_type`: the type the warehouse gives the number written in the expression.
- `sign` of a `remainder`: `"the dividend's"`, `"never negative"`, or `"negative when both are"`. `"negative when both
  are, or wraps"` is Databricks's `pmod` between INT or BIGINT: it adds the divisor to every negative remainder, and
  between two negative numbers that sum can wrap round to a wrong one without an error. Other warehouses must then
  give the right number, which is the known difference "Databricks pmod that wrapped round".
- `fails` of a `remainder`: `"on the smallest number over -1"` is ClickHouse's between two signed columns. The smallest number of the
  first column's own type over -1 fails with "out of range", although 0 is left. Other warehouses must give 0 there, which is the known
  difference "ClickHouse remainder that fails". Any other failure is wrong, and calculating with such a remainder is refused.
  `"NULL on the smallest number over -1"` is `moduloOrNull`, which gives NULL on that one row. `moduloOrZero` gives 0 there, which is right.
  The SQL for the other warehouses looks for that row first, so they give the same.
- `rounding` and `on_zero`: how a divide ends. `"NULL, also when too large"` is Databricks's `try_divide`
  and BigQuery's `SAFE_DIVIDE`: an answer that does not fit its type once rounded is NULL there as well. Elsewhere such a
  divide fails, or gives the right number where a larger type holds it, which is the known difference "NULL for an answer too
  large". A quotient of two whole numbers is too large only for the smallest number over -1, so there the written SQL looks for that
  row first and nothing differs: `SAFE.DIV`, `TRY(a // b)` and ClickHouse's `intDivOrNull`. `"zero, also when too large"` is
  `intDivOrZero`, which gives 0 on that row and on zero. A greatest or a least that skips NULL would hide it, so that is refused. A `whole-number divide` is cut to a whole number from the exact quotient. An add, a subtract and a multiply round halves away from zero.
- `digits` and `rounding` of a `round` or a `round a whole number`: the decimals it keeps, or below zero how many digits before the point
  become zeros, and which way: `half away from zero`, `half to even`, `toward zero`, `down` or `up`. Floor is
  `down`, ceiling is `up` and truncate is `toward zero`.
- `digits` and `rounding` of a `round a PostgreSQL divide`, whose one operand is an `exact divide` with `inner = "by value"`.
  PostgreSQL rounds the quotient to decimals it picks from the two values, and then rounds that as asked. A quotient just below a half or a
  whole number can become it first: `floor(1999999999999999999::numeric / 1000000000000000000)` is 2 there. Other warehouses round
  the exact quotient once, which is the known difference "PostgreSQL divide rounded twice", and only where no other operation uses the
  answer. Each side then has to be exactly its own number, even where both are equal. Where the dividend needs at most 16
  digits, once its point is moved by the divisor's decimals and `digits`, both ways give the same; `digits` below zero move it no less than 0 does. That is an
  `exact divide` rounded as asked, or for `floor`, `ceil` and `digits` below zero one that keeps enough decimals inside a `round`.
- `exponent` of a `whole power of a decimal`: 2, 3 or 4, as written. This is PostgreSQL's power of a decimal column. It is the
  exact power, rounded half away from zero to 16 decimals, less the whole part of the power's base-10 logarithm, and never to fewer
  decimals than the column has. The checker works that number out from the column's own value, as `power_var_int` in PostgreSQL's
  numeric.c does, and the answer has to show exactly that many. A power of a whole number, and one of at most 16 digits, loses
  nothing. Any other gets the known difference "PostgreSQL drops last digits of a power", which strict refuses. Every other
  warehouse multiplies and must give the exact power. BigQuery's `POWER(a, 2)` is a multiply, so it is read as one. Its cube and 4th
  power are read as multiplies only where the types prove its last decimal right: at most 9 decimals in the power, and at most 9
  digits before the point of a column that is cubed, or 6 to the 4th.
- `keeps` of a `square root of a decimal`: `9`, `9, in binary` or `by value`. Only BigQuery and PostgreSQL answer with a decimal. Other
  warehouses give a 64-bit floating-point root, which is the known difference "digits of a decimal's square root", and only where no
  other operation uses the answer. Each side then has to be exactly its own number, even where both are equal.
  - PostgreSQL's `by value` keeps 15 decimals, 2 fewer for each further group of 4 digits before the point and 2 more for each
    group of 4 zeros after it, but never fewer than the value has.
  - BigQuery keeps 9, but works them out with 94 binary digits after the point (`NumericValue::Sqrt` in googlesql), so the last
    one can be 1 off. The smallest number it rounds wrongly is 609507855.732797730. With at most 8 digits before the point it is
    always the exact root rounded, which is `9`, and PostgreSQL gives the same with `ROUND(SQRT(CAST(a AS numeric(69,40))), 9)`.
  - Why 8 is safe: let u be 2^-94, s the number scaled to between 0.5 and 2, a the root so far and d the rest BigQuery keeps
    beside it. E = |a^2 - s(1 - 2d)| is at most 2u at the start, and each step makes it at most (1 + d)^2 E + 6u. d is exactly 0 by
    the 8th step, and the products of (1 + d)^2 stay below 4, so E ends below 200u. Scaled back, the square of the root is off
    by less than 0.69 in units of 1e-18. The square of a half step is k(k + 1) + 0.25 in those units, and the number itself is a
    multiple of 10^9 in them. So only a k whose k(k + 1) is such a multiple can be near enough, as all others are 0.75 or more
    away. Those k end in 000000000, 212890624, 787109375 or 999999999. `test_decimal_root.py` tries all 40,000 below 10^13.
- `steps = "signed 128-bit"`: on ClickHouse, a number on the way or the answer can wrap round to a wrong
  one without an error. `steps = "exact, NULL when too large"` is what `try_add` and `SAFE_ADD` do between decimals.
  Most other warehouses fail there, or give the right number where a larger type holds it, which is the known difference "NULL for an
  answer too large". A BIGNUMERIC holds some numbers of one more digit, which are not NULL.
  `steps = "exact, held in 128 bits"` is Snowflake's, on a sum or product of 38 digits under a divide whose zero divisor becomes NULL.
  Snowflake keeps a number of 39 digits there when signed 128 bits hold its last decimals, and fails past them. So the requirement
  says which numbers fail, and a target that fails for one Snowflake keeps is wrong.

- `hides`: the warehouse may answer without noticing a divide by zero inside one operand. `"beside zero or
  NULL"` is Snowflake's: it does so beside a value it knows to be NULL in every row or, in a multiply, zero in
  every row. `"after NULL"` is DuckDB's: it does so after an operand that is NULL for a whole block of rows.
  `"beside NULL"` is BigQuery's, Databricks's and PostgreSQL's: they skip one side of an operation when the
  query itself defines the other as NULL, as `CAST(NULL AS INT)` in a sub-select does. Databricks's and
  PostgreSQL's `greatest` and `least`, and Snowflake's versions that skip NULL, work out every side, so they
  have no mark. BigQuery does it beside any
  column that is NULL in every row. In a small query, BigQuery and Databricks also stop at the first NULL they come
  to. It depends on how the table is stored and how the query is written,
  so the saved answers show few of them. Other warehouses fail there, which is the known difference "divide by
  zero that went unnoticed": the source's answer may only be NULL, or 0 on Snowflake, and only where a divide
  inside the marked operand is over zero. An add or subtract around a marked multiply would make another number of that
  0, and floating point can make NaN of it, so both are refused. The failure of a square root below zero can go unnoticed
  in the same places, but only as NULL, and only where another side of the same marked step is NULL. That is the known difference
  "square root of a negative number that went unnoticed". A third failure can too: a side too large for its type, in a
  marked divide or remainder with `on_zero = "NULL"`. The dividend can be missed beside a divisor that is NULL or 0: on
  BigQuery for `/` and `MOD`, never for `DIV`; on Databricks for `/`, `%` and `DIV`; on Snowflake for decimals. The divisor can be
  missed only beside a dividend that is NULL: on BigQuery for `/`, and for `DIV` and `MOD` of decimals; on Snowflake; and on
  Databricks for `/`. `DIV`, `MOD` and `%` of two whole numbers have no mark for a divisor.
  For `/`, Databricks missed either side only on a row written in the query, and never on a stored table. BigQuery missed the
  dividend only on a written row, and the divisor also on a stored table of one row; with two rows it failed. The others were
  seen in a table of one row. The saved answers do not say which they came from, so the check allows it on all of them.
  That is the known difference "number too large that went unnoticed", and only the source's NULL beside the
  other one's failure is excused by it. A NULL from both is wrong there, because the SQL written for the other one must fail.
  `"beside NULL, not beside zero"` is for the functions that give NULL or 0 over zero: `DIV0` and `DIV0NULL` on Snowflake, and
  `SAFE_DIVIDE`, `SAFE.DIV`, `SAFE.MOD` and `SAFE.POWER` on BigQuery. None of them makes NULL or 0 of a failure inside them, but
  they may not notice one beside a side that is NULL: a divide by zero, or a number too large for its type. They always notice it
  beside a zero. `DIV0NULL` always notices its left side, and `SAFE.POWER` its base, so neither has the mark for that side.
  Databricks's `try_divide` misses its left side beside 0 too, and keeps `"beside NULL"`. All of them were missed only on a row written in the query or
  in a stored table of one row, never with two rows. Only what was measured may stand inside: adding, subtracting, multiplying,
  dividing, changing the sign or the type, and a rounding or `ABS` that cannot be too large. One side may also be `SQRT` or a whole
  number's `ABS` of a column alone, where the other side is a column or a written number: both in `SAFE_DIVIDE` and `try_divide`, only
  `ABS` in `SAFE.DIV` and `SAFE.MOD`, and only `SQRT` in `SAFE.POWER`, `SAFE.CSC`, `DIV0` and `DIV0NULL`. A negative root missed beside
  NULL is the known difference "square root of a negative number that went unnoticed". Databricks's root is NaN and never fails.
  In `SAFE.DIV` and `SAFE.MOD` one side may also be a `DIV` or `MOD` of two columns beside a third column, all INT64 or all plain
  NUMERIC, or beside a written number where they are INT64. An inner divide by zero may be missed in both, and a quotient too large
  only in an inner `DIV`. `SAFE.DIV` missed its left side only on a row written in the query, and never on a stored one.
- `SAFE.` before a BigQuery function makes the function's own failure NULL, and no failure inside an argument. `SAFE.DIV` has
  `on_zero = "NULL, also when too large"`. `SAFE.ROUND`, `SAFE.CEIL` and `SAFE.FLOOR` have `past = "NULL"` where the types allow an
  answer too large, and are the plain function where they do not. Elsewhere such an answer fails or is the right number, which is the known
  difference "NULL for an answer too large". `SAFE.ABS` of a whole number is the size of its other sign, which `past = "NULL"` makes NULL
  for the lowest one. `SAFE.POWER` has `"NULL"` for zero to a power below zero and for a number below zero to a fraction, and
  `past = "NULL or zero"`. `SAFE.CSC` has `at_zero = "NULL"` and the same `past`, and is NULL on every warehouse.
- DuckDB's `TRY(x)` is NULL where anything inside `x` fails. It is read as `x` with the NULL setting on every step that can fail, so
  a failure outside the `TRY` still fails. DuckDB misses such a failure in a table of one row when it comes after a `TRY` that is NULL,
  so a calculation that can fail is refused there, and read before the `TRY`. `past = "NULL"` on a `round a whole number`, a `greatest common divisor` or a `lowest common
  multiple` is that. No target has such a step, so there the answer fails or is the right number, which is the known difference "NULL
  for an answer too large".
- `below_zero = "NULL"` on a `square root` is BigQuery's `SAFE.SQRT`. A failure inside its operand still fails. A divide that
  is too large below zero fails on BigQuery and PostgreSQL, but is minus infinity elsewhere, so the root there is NULL. That
  is the known difference "NULL for the square root of a divide too large below zero". It is allowed only where the operand
  is one divide of two columns or numbers, both finite; any other calculation that can be too large is refused.
- A side of a divide that floating point does not hold can disappear where the divide turns a zero into NULL. BigQuery and
  PostgreSQL fail on `(a + a) / NULLIF(b, 0)` when the sum is too large, and PostgreSQL also on `(a * a) / NULLIF(b, 0)`
  when the product is too close to zero. Elsewhere the side becomes infinity or zero and the divide is NULL: over a zero or
  a NULL, beside a dividend that is NULL, or over a side that became zero, as the product does, or the reciprocal of a sum
  too large. That is the known difference "NULL where a side does not fit in floating point". Strict refuses it, and only
  the source's failure beside the other one's NULL is excused by it: never a number, an infinity or NaN that was in the
  input, or a whole number too large. A sum or difference of the divisor itself and one more column or number, as in `(a -
  b) / NULLIF(b, 0)`, has no such row, because it is NULL with the divisor and is the other number where the divisor is 0.
  BigQuery itself was seen to miss such a number in a query of one row, in the places given above for `/`. PostgreSQL never
  does, so from BigQuery to PostgreSQL the difference is "number too large that went unnoticed".
- `past = "wraps"`: on ClickHouse, a whole-number answer outside its type wraps round to a wrong one
  without an error. `past = "multiple below"` is what it does when it rounds an unsigned number: 255 to tens is
  250, not 260. Other warehouses must then give the right number, which is the known difference "ClickHouse
  rounded down on unsigned overflow". `past = "NULL"` is what `try_add` and `SAFE_ADD` do: only the step's own answer becomes NULL, and a failure
  inside one of its sides still fails. Without `past`, such an answer fails.
  On a `negate`, `past = "wraps"` is a decimal minus sign that gives back the smallest number 32, 64 or 128 bits
  hold unchanged, still negative. No column holds that number, but a sum or a product can be it. On an `absolute
  value` it is the same.
  On a `round` of a sum, a difference or a product, which can have a few more digits than its type says, `past =
  "wraps"` is ClickHouse's: in 128 bits the rounded number wraps round to one of the other sign. `past = "wraps before digits
  are cut"` is Snowflake's: what it adds to round wraps round first, and then digits are cut off, so the wrong number is
  another one. Its `FLOOR` and `CEIL` do so only for a number without decimals. Other warehouses must give the right number, or
  fail where it does not fit, which is the known difference "rounding past 38 digits that wrapped round". Giving the
  same wrong number counts as wrong. Calculating with such a rounding is refused.
- `nan`: what the `sign` of a floating-point NaN is: `0` or `1`.
- `nulls` of a `greatest` or a `least`: `skipped`, so only NULLs give NULL, or `NULL if any`. Both take two numbers. One of
  three is the first two, then the third, all in the one type the whole call has. A side that type does not hold fails,
  even when it is not the answer. Under a `greatest` that skips NULL, a divide that gives NULL where the source fails
  would become an ordinary number, so no known difference covers that and it is refused.

Between floating-point numbers the operations are `add floating-point numbers` and so on, `divide
floating-point numbers`, `negate a floating-point number`, `absolute value of a floating-point number`, `sign of a
floating-point number`, whose answer is floating point too and NaN for NaN, `remainder of floating-point numbers`, `greatest floating-point number`, `least
floating-point number`, `square root`, `power`, `long side of a right triangle`, `logarithm of 1 plus a number`, `secant`, `cosecant`, `error function`,
`1 less the error function`, `gamma`, `logarithm of gamma`, `2 to the power of a number` and
`round a floating-point number`. Each one's answer but that of a power and of the nine after it is
rounded once, to the width `result` says, and of two numbers as near, to the one whose last bit is 0. They have:

- `past`: what an answer too large for the width, or rounded to zero from another number, becomes:
  `infinity or zero`, `error or zero` or `error`. `NULL or zero` is what BigQuery's `SAFE_MULTIPLY` does when two finite
  numbers make one too large. Infinity and NaN in a side stay what they are.
  A target has to show such an answer in its own way, whatever the source does. PostgreSQL fails, except in `hypot`, `erf` and
  `erfc`. BigQuery fails for one too large and gives zero for one too small, except in `IEEE_DIVIDE`. The others give infinity or zero.
- `on_zero`: `infinity or NaN`, `error`, or `error unless NaN` when a NaN over zero is NaN.
- `rule` of a `remainder of floating-point numbers`. `exact` is C's `fmod`, as DuckDB and Databricks answer: no digit is lost,
  and a zero has the dividend's sign. `divided` is `a - b * trunc(a / b)` with each step rounded, as Snowflake and ClickHouse
  answer. 1e17 and 11 leave 10 by the first and 16 by the second, and 1 and infinity leave 1 or NaN, so neither may stand for the
  other, and there is no known difference for it. BigQuery, ClickHouse, PostgreSQL and Snowflake have no short SQL for `exact`, so it
  is refused there, except by a power of two written in the query. The checker works that power out from the written number itself,
  and the tree has to name the same one. `on_zero` is `NaN`, `error` or `NULL`. An exact one is never too large, so its `past` is
  `never`. The steps of a divided one can be: 1 and 5e-324 give minus infinity, where PostgreSQL fails. BigQuery's divide does not
  fail there, but its multiply can. Both are the known difference "outside what floating point holds". A side of another type
  becomes a 64-bit number first. An `exact` one answers in 32 bits between two 32-bit columns, and on DuckDB also between a 32-bit
  column and a decimal or whole number, which becomes a 32-bit number first. A ClickHouse number of 20 digits or more is refused
  elsewhere, because its last bit can differ there, and beside a multiple of the divisor that bit moves the answer by almost the
  whole divisor.
  Two more rules move an answer below zero up, where one side is a 64-bit column and the other a column or a written divisor. `exact, plus the divisor below zero` is Databricks's
  `pmod`: it adds the divisor and takes the exact remainder again, so -5 and 3 leave 1, but -5 and -3 leave -2. Only DuckDB can do
  the same. `divided, plus the divisor's size below zero` is ClickHouse's `positiveModulo`: -5 and -3 leave 1. It fails where the
  divisor is -1.7976931348623157e308 and the dividend is between that and zero, so the SQL for the others fails there on purpose.
  Every signed whole and 32-bit type has such a lowest divisor, so only an unsigned or decimal one is read. An unsigned dividend is
  never moved up, so 77 and 0.07 leave -1.42e-14: that is the `divided` rule.
- `zero` of a `sign of a floating-point number`: whether -0 gives -0 or 0.
- `rounding` and `zero` of a `round a floating-point number`, which gives a whole number: which way it rounds, as
  above, and the sign of an answer that is zero. -0.4 becomes -0 where `zero` is `keeps its sign`, and 0 where it
  is `has no sign`. The two are different answers, because 1 divided by them can be two different infinities.
- BigQuery can give a zero the other sign. It works a calculation out once for each value a stored column repeats, and all the
  zeros among those answers can then come back with one sign. This was seen for `*`, `/`, `POW`, rounding and everything
  around them, in tables of 900 rows. It was not seen where the values are all different, where every zero has the same sign,
  or on rows written in the query, so no saved answer here shows it. BigQuery also stores -0 as 0, so a column there
  never holds one. Moving a column with -0 in it to BigQuery changes the column, which is not part of any translation here. A requirement does not say any
  of this. The checker works out from the steps which zeros each of them can give, and a tree from BigQuery that can give both
  must have `zero that may lose its sign` around the whole expression.
    - "sign of a zero on BigQuery" is named where the answer itself can be 0 or -0, from or to BigQuery. Strict allows it and lists it:
      the two are equal, and no other number changes.
    - "number changed by the sign of a zero on BigQuery" is named where such a zero gives an infinity inside the expression, as in
      `IEEE_DIVIDE(1, ROUND(a))`, to an odd power below zero, or in a cosecant or a gamma. Strict refuses it. Adding 0 to the zero first, or
      `ABS` around it, makes its sign certain. Adding 0 to the infinity does not.
    - Both names must be there exactly where they belong, whether or not an answer shows the difference. An answer may differ only as a
      step that gave a zero, worked out again with the other sign, makes it, only on BigQuery, and only beside the right answer.
- `rounding` of a `round a floating-point number into a BIGINT`, which is what Databricks's `floor` and `ceil` do. A number past either
  end of a BIGINT becomes that end, as infinity does, and NaN becomes 0. Nothing fails, so `floor(1e300)` is 9223372036854775807. The tree also
  says in `ends` whether the number can be NaN or past an end at all. It cannot, so `ends` is `never`, when it is the quotient of
  two whole numbers and the first has at most 32 bits or the second is written and is not 0, 1 or -1. The checker works that out from the
  types itself. The answers are compared as whole numbers, because floating point does not hold 9223372036854775807.
- `cast a floating-point number to a decimal` has no settings. Databricks's `floor` and `ceil` with digits do it to a column,
  or to one calculation of columns and written numbers, before they round: into DECIMAL(30,15) for a 64-bit number and
  DECIMAL(14,7) for a 32-bit one. The calculation is first rounded to its own width, so `floor(4.35 * 100, 2)` of two 64-bit
  columns is 434.99. A zero divisor in it must fail as one, and NULL over zero is NULL. Where a product or quotient rounds to
  zero, PostgreSQL fails, which is "outside what floating point holds". The checker accepts that only there: not for an exact
  zero, a smaller number that is kept, or another warehouse. It takes the shortest text that reads back as
  the number, as a 64-bit number at either width, and rounds that once, halves away from zero. So `ceil(5e-16, 0)` is 1, and
  `floor(999999999999999.9, 2)` ends in .90, where the exact number ends in .875. In a 32-bit column `floor(6.2, 1)` is 6.1, because the
  column holds 6.199999809265137. For 32 bits the exact number gives the same decimal as the text. NaN, infinity and numbers from 1e15 on,
  or from 1e7 on, fail. BigQuery and ClickHouse give the right number for some of those, which is "answer too large for its type".
  A NULL there is wrong. On rows written in the query Databricks gives NULL for NaN and infinity itself, so its answers are saved from
  rows that went through a shuffle, as stored ones do. Around such a `floor(a, 2)` only a minus sign, another rounding, and a
  calculation with a number written in the query are read. Beside another column, NaN could become NULL or fail depending on that
  column, and `greatest` or `isnan` would make an answer of that NULL: `greatest(b, floor(a, 2))` was seen to give `b`. Those are
  refused.
- `digits`, `rounding`, `rule` and `zero` of a `round a floating-point number to decimals`. `rounding` is `half away from zero`, `half to even` or `toward zero`. `rule` says
  which number is rounded: `the exact number` that is stored, `the shortest text` that reads back as it, or `the product` with a
  power of ten, rounded to 64 bits, where a half goes the way the exact product lies. 2.675 to two decimals is 2.67,
  2.68 and 2.67. No answer is too large, and infinity and NaN stay as they are.
  A 32-bit column always has `the exact number`, as Databricks and DuckDB do there, and the answer is rounded once to 32 bits. Their
  rounding to tens, halves to even and `trunc` are written as steps in 64 bits with one cast back to 32. ClickHouse takes every step in
  32 bits, so 1.15, which is stored just below a half, is 1.2 there and 1.1 on the other two. Snowflake and BigQuery have no 32-bit numbers.
  Where the target has no short SQL for the source's rule, it rounds by its own, which is the known difference "halves of a
  floating-point number rounded to decimals", and only where the rounding is the last step. Each side then has to be what its own
  rule gives, on every row. Snowflake's own is `the nearest product`, which does not look at the exact one.
  Halves to even are Databricks's `bround`, which rounds the shortest text, and DuckDB's `round_even`, which rounds the product. Only a true
  half goes to the even digit. PostgreSQL, ClickHouse and DuckDB can round the text that way too, so `bround(a, 2)` is exact there. Snowflake and
  BigQuery round the exact number, and every warehouse but DuckDB needs the same known difference for `round_even(a, 2)`.
  Toward zero is BigQuery's `TRUNC(a, 2)`, which cuts the exact number, so 0.29, which is stored just below, is 0.28. Every
  other warehouse has SQL that gives the same number. Each cut is made on its own: `TRUNC(TRUNC(a, 3), 2)` of 0.291 is 0.28, and
  `TRUNC(a, 2)` of it is 0.29.
- `digits`, `rounding`, `rule` and `zero` of a `round a floating-point number to tens`. `digits` is below zero, from -1 to -9, and
  `rounding` is `half away from zero`, `half to even` or `toward zero`. BigQuery rounds `the exact number`, and turns a whole number into floating
  point first, so `ROUND(9007199254741005, -1)` is 9007199254741000. Databricks rounds `a text of the number`. Below 9007199254740992
  the two always agree, and to the nearest ten they agree for every number, so Databricks's `round(a, -1)` is read as `the exact number`.
  Further out a text can sit on a half that the number is beside, and Databricks has no one text there. Of a stored row it takes the
  shortest, so `round(4.935945191598065e16, -2)` is 4.93594519159807e16. Of a row written in the query it mostly takes the exact number,
  which gives 4.93594519159806e16. So every other warehouse gets the known difference "halves of a floating-point number rounded to
  decimals", even where the two answers are equal, strict refuses it, and nothing may stand around it. DuckDB and ClickHouse round the
  shortest text, and BigQuery, PostgreSQL and Snowflake the exact number. With halves to even, PostgreSQL rounds the text too. The checker holds each side to its own rule on every row. Databricks's
  saved answers to these are those of stored rows: their rows go through `REPARTITION(1)`, which gave what a physical table gave on all
  3,618 numbers compared, and each entry keeps its own `statement`. `bround` to tens is read the same way, with halves to even. No number was found whose text rounds to another
  hundred than the number does, but to hundreds it keeps the difference like the others.
- `below_zero` of a `square root`: `error` or `NaN`. The root of -0 is -0. An `error` is a failure of its own, "square root
  of a negative number", so failing for another reason is wrong.
- `zero_to_negative`, `zero_to_minus_infinity`, `negative_to_fraction`, `minus_infinity_to_fraction`, `negative_to_nan`
  and `one` of a `power`: the cases that warehouses answer differently, each `error`, `infinity`, `NaN` or `1`. 0 to a
  power below zero is infinity, with the sign of the 0 when the power is odd. `one` is 1 to the power of NaN, and 1 or -1 to
  the power of an infinity.
- `measured_max_ulps` and `measured_max_ulps_near_one` of a `power`: how many neighbouring 64-bit numbers the
  warehouse's answer may be from the exact one rounded once. No warehouse promises the last digits of a power, so these are the most
  that was measured, and not a promise. The second is for a base whose size is within 1/16 of 1, where ClickHouse was up to 89 off
  and is 2 off at most elsewhere. The others are 1 off at most. Two warehouses are then up to both limits apart, which is the known
  difference "last digits of a power". 0, infinity, NaN, NULL and failures have no such room, and neither has a power of 0, 1 or -1, or a number to the power of 0. Two equal answers still have to be within the target's own limit. Calculating with a power could make the
  gap any size, so that is refused. A column to a written 2 is one multiply on Snowflake, Databricks, BigQuery and
  ClickHouse, so it is required to be `multiply floating-point numbers` there, with no room at all.
- `measured_max_ulps` of the nine maths functions from `long side of a right triangle` to `2 to the power of a number`: the same, for
  the known difference "last digits of a maths function". It is the most measured of the warehouse's own function, or of the SQL
  written there in its place. The checker allows no more, except that Snowflake, DuckDB and Databricks lose digits of a secant or cosecant of
  an angle above 1 in size that is close to a pole. There the limit grows with the size of the exact answer: 10 from 10^12, 60 from
  10^13, 800 from 10^14, 7,500 from 10^15, 42,000 from 10^16 and 150,000 from 10^17. The most that was measured at 15,151 such angles
  was 9, 57, 742, 7,263, 40,740 and 143,270, the same on all three. Databricks does so only on stored rows, and is 1
  off at most on rows written in the query, so its saved secants and cosecants are those of stored rows, through `REPARTITION(1)`.
  Calculating with one is refused as well.
  Near the top of floating point, a long side whose exact answer rounds to infinity may be the largest number instead, if the exact
  answer is no more steps past that number than the warehouse's limit. The difference "outside what floating point holds" has to be
  named too. No other answer may stand for an infinity, and an infinity may not stand for a number.
  The logarithm of gamma below zero crosses zero between whole numbers, where a few steps mean nothing, so there an answer may also
  be 0.0000000000003 off. ClickHouse's own `lgamma` can be off by more than 2 beside a whole number below zero, so it is read only for
  an operand that cannot be below zero, and SQL written for ClickHouse does not use it there.
- `at_pole` of `gamma` and of its logarithm: what they give for zero, for a whole number below it and for minus infinity. `error`
  fails with "out of range", but the logarithm for minus infinity is infinity. `infinity or NaN` is gamma's infinity with the sign
  of a zero, and NaN for the others. `infinity` is the logarithm's.
- `minus_one_and_below` of a `logarithm of 1 plus a number`: `NULL`, or `minus infinity or NaN`, which is minus infinity for -1 and
  NaN below it. `at_zero` of a `cosecant`: `error`, or `infinity` with the sign of the zero.
- `null` of `is not a number`, `is infinite` and `is finite`: whether NULL gives `NULL` or `false`. NaN is neither infinite
  nor finite. The answer is `true or false`, which is never 1 or 0. ClickHouse's own functions answer with a number, so
  their `result` is `"uint8"`, and the answer must be 1 or 0 on every warehouse. Only such a number can be calculated with.
- `replaces` of a `replace a floating-point number`: `NaN`, where NULL and infinity stay, or `NaN, infinity and NULL`. The
  second side comes back as it is, also when it is NULL, NaN or infinite. A failure of the first side is never replaced.
- `worked_out` of the same: `when needed`, where a replacement that would fail does no harm on a row that keeps its
  first side, or `always`, where it fails there too. SQL is refused for a warehouse that would fail on other rows than the source.
- `base` of a `whole power that stops at the largest number`: 2 or 10. The operand is the exponent. The answer is 0 for one below
  zero, and the largest number of `result` for every power past that type. It never fails.
- `counted` of a `count of the 1 bits`: the bits the number is written in first. One below zero is written as 2 to that power
  more than it is, so -1 has that many. Databricks and BigQuery count in 64 whatever the type.
- `operands` of a `bucket from a list of bounds` or a `bucket of a floating-point number from a list of bounds`: the number, then each
  bound, lowest first. The answer is how many bounds are not above the number, so equal bounds each count, and NULL for NULL. An exact number is
  compared exactly, whatever its decimals are. `nan` of the second is the bucket of NaN: `NULL`, or `the last bucket`. A calculated number too large for the
  source's type fails there and may give its bucket elsewhere, which is the known difference "answer too large for its type".
- `base`, `below_zero`, `letters` and `whole_groups_of` of the `digits of a whole number`. The answer is `text`, compared letter by
  letter. `below_zero` is `"minus sign"`, `"error"`, `"NULL"`, or `{ bits = 64 }`, where a number below zero is written as 2 to that power more
  than it is. `letters` is `capital` unless it says `small`, and always `capital` up to base 10, which has no letters. Zeros go in
  front until the number of digits is a multiple of `whole_groups_of`, which is 1 unless it says otherwise.
  Where a ClickHouse number went round before its digits were asked for, every other warehouse must fail, which is the known
  difference "ClickHouse answer that wrapped round". Digits of the number that did not fit are never right.
- `past` and `null` of a `cast to a whole number`, which only checks the range. A decimal is cut or rounded by a `round` inside it first.
  `past` is `wraps`, `error` or `NULL`. Past the type, other warehouses fail where ClickHouse's answer wraps, or give the same number as
  ClickHouse where it does not matter, as in `toUInt8(-1) * 0`. That is the known difference "ClickHouse answer that wrapped round", and
  the number that does not fit is never right. `null` is `error` for a ClickHouse cast to a type that is not `Nullable`, with its default
  `cast_keep_nullable = 0`. It fails with "cast of NULL", where other warehouses give NULL. That is the known difference "ClickHouse cast that fails on NULL",
  which is allowed only there, and refused inside anything that skips NULL. `null` is `NULL or error` for a ClickHouse cast of a decimal
  that may be past the type, except `accurateCast`. ClickHouse keeps a number under each NULL, and such a cast fails when that number is
  past the type. Which number depends on how the value was stored: usually 0, but `nullIf(x, 9999)` keeps 9999, so `toUInt8` of it fails.
  The failure is right only on a row where the kept number, worked out from `under_null`, is past the type. Elsewhere it is NULL, under the same known difference.
- `null` of a `cast to a decimal`, which changes no number: the same as for a cast to a whole number. It is read only where the type holds every value
  of its operand's type, and a `round` inside it takes away the decimals it has no room for first. Snowflake, Databricks and DuckDB have no decimal of more
  than 38 digits. They give the number in the shortest type that holds every value cast, but only where the cast is the whole expression. Inside
  another operation the long type decides the answer, so that is refused there.
- `replaced` and `with` of a `replace a whole number`: the number that is replaced, and the one that takes its place.
- `function` of a `random number from a seed`: `databricks rand`, `databricks random`, `databricks randn` or `snowflake random`. Its operand
  is the seed, a written whole number of 64 bits. It is read only as the whole expression. No other function gives the same
  numbers, so every other warehouse refuses it.
- `of`, `past` and `list_nulls` of a `length of a list as a vector`. `of` is `sum of the sizes`, `root of the sum of the squares`, `sum of
  the squares` or `largest size`. Each square is rounded to 64 bits before it is added, or as it is added. A NULL list gives NULL, an
  empty one 0, and a NULL inside one fails with "NULL in a list". NaN wins in the sums and is skipped for the largest. Numbers may be
  added in any order, so a sum may be off by a number of last digits that is proven from the length of the list. For the sum of the
  squares it also grows with how many squares are below the smallest normal number, and the sum is 0 only where every square rounds to 0.
  That is the known difference "last digits of a vector's length". The largest has no such room. PostgreSQL fails where finite numbers
  make a sum too large, but not because infinity is in the list. Calculating with a length is refused.
  `list_nulls` is `never` for ClickHouse, whose lists cannot be NULL or hold one, and `possible` elsewhere. ClickHouse refuses a length
  where it is `possible`. A stored BigQuery column never holds such a NULL either, but a column made by a query can, and both have the same type.
- `empty`, `past` and `list_nulls` of a `product of a list in order`. It starts at 1, multiplies from the first number to the last and
  rounds once after each, so there is no room in the last digits. A NULL is skipped. A NULL list, and one of NULLs only, give NULL. `empty`
  is what a list with nothing in it gives: `NULL` on DuckDB, `0` on ClickHouse. PostgreSQL fails at the first step between two finite
  numbers that is too large, or too small to be anything but zero, whatever comes after it. `list_nulls` is as above. BigQuery has no SQL
  that multiplies in order, so it refuses every product.
- `fails` of a `greatest common divisor` or a `lowest common multiple`: `"on zero and the type's limits"` is ClickHouse's. It fails with
  "division by zero" when a side is 0, and with "out of range" on a type's smallest number beside -1, and on the smallest and largest
  number of a signed answer of 64 bits or more. Other warehouses give the right number, or fail where it does not fit, which is the known
  difference "ClickHouse gcd or lcm that fails". The checker works out which rows fail, and any other failure is wrong. A multiple that
  does not fit 64 bits or more has `past = "wraps"` as well, which is a difference of its own.
- `nan` of a `greatest floating-point number` or a `least floating-point number`: `wins` when one NaN makes the answer NaN,
  `skipped` when only NaNs do, or `gives the first side` when a NaN on either side makes the first one the answer, as in
  ClickHouse's `max2` and `min2` with their sides the other way round. Of 0 and -0, the first is the answer.
  ClickHouse's `clamp(a, 0, 10)` is the least of 10 and the greatest of `a` and 0. NaN `wins` in the greatest and is `skipped` in the
  least, so NaN gives 10.
- `as_float` in `types`: how each side that is another type becomes floating point first. `nearest` rounds
  it once. ClickHouse has two more. `digits, then divide` rounds its digits as a whole number, then their
  quotient by a power of ten. `digits to 64 bits, then divide` rounds those digits to 64 binary digits
  before that. `inner_as_float` is the same inside `inner`.

Each entry of `types` holds the columns' digits and decimals, or a type's name such as `"int64"`,
`"uint8"` or `"float64"`, and the answer's. `as_decimal` holds the decimal each whole number, or `inner`, is turned
into beside another decimal, and `inner_as_decimal` the same inside `inner`. `result` is what the
operation asks for, or `"by value"` when the values decide the decimals. `answer_type` is the
warehouse's own type where that differs, or `"by value"` where it has none. The columns are called `a` and
`b`, unless `columns` names them. Those names are ones the SQL we write uses itself, such as `l` and `z`, and it must
still read the columns.

`[not_covered.features]` names the features listed under the form that its requirements leave out, by
their exact ids, and `[not_covered.columns]` the kinds of column, each with the reason. `progress.toml`
shows both. A form is not finished while anything is left out.

Each `[[left_out]]` proves one of those claims. `refused` is SQL that is valid on the warehouse and that its reader
must refuse, and `read` is SQL as close to it as possible that the reader must read. Every claim about columns needs
one, for each warehouse and each function it is about. A claim about a feature has one when the feature is left out
because it is not read. When a reader learns to read such SQL, it becomes a requirement with its own tree and answers.

`scripts/form_requirements` works out the input rows from the types. For two columns they are NULL,
zero, the smallest and largest values, every sign, answers a third, a half and two thirds of the way
between two last decimals, answers as close to a last decimal or a half as the types allow, and answers
around the largest one the answer's type holds. An add, a subtract and a multiply are also tested
around the largest number 128 bits hold, and on sides past the answer's type that cancel out. Behind a minus
sign or in an absolute value they are also tested on the smallest number each storage of ClickHouse holds, and on the one beside it. Whole numbers
are tested at both ends of their type, on answers at both ends of the answer's type and just past them, and
around the most digits of each decimal they are turned into. One that is cast to another type is tested up to 2 either side of zero, of each end of
that type and of where it has gone round once, and a decimal also on a last digit and a half either side. A divide
inside another is tested on the inner one's rows, and on pairs whose answer changes if the inner one is
not rounded first. For one column they are its extremes, the values nearest zero, and those that matter
beside a constant. A rounding is tested on both sides of the points where its answer changes, after an even and
an odd digit, near zero and near the largest value. One of a divide is also tested on answers that the divide's
own rounding moves onto such a point. A whole-number divide and a remainder are tested on exact multiples of small and
large divisors and on the last digit either side of each, in all four pairs of signs, up to the largest answer and just past it.
A greatest and a least are tested on equal numbers and the closest ones either side, small and as large as both types hold, and
around the number written beside a column. Floating-point columns are tested on both zeros, both infinities, NaN, both ends of the
type, answers halfway between two numbers and just past it, and answers just past both ends. Rounding one is tested
on both signs of whole numbers, of halves and of the numbers next to them, near zero and where the numbers stop
having halves. One that becomes a decimal first is tested beside
multiples of the last digit kept, where the texts have 15, 16 and 17 digits, and beside 5e-16 and 1e15. One that goes into a BIGINT is also tested on both ends of it and the
next numbers either side, and on quotients of whole numbers that floating point makes a whole number of, such as 9007199254740995 and 3. A whole number that
becomes floating point before it is rounded is tested on the first ones halfway between two, 9007199254740993 and 9007199254740995. Rounding to decimals or to tens, which scales by a power of ten, rounds and scales back, is tested on numbers whose scaled
number is at and beside whole numbers and halves, such as `1.005`, `2.675` and `0.29`, and next to both ends of the type. A cut to decimals is tested on the numbers nearest to written decimals of
3 to 17 digits and those beside them, and on `1.1400000000000001` and `1.11805`, which rounding twice gets wrong. Some of them tell a divide by 10
from a multiply by 0.1, which warehouses round differently. A square root is tested on whole roots, both ends, numbers just below zero and those whose exact
roots come closest to the middle of two floating-point ones. A power is tested on every pair of special numbers, on numbers near 1 to huge
powers, on both sides of the edge of `measured_max_ulps_near_one`, and on answers closest to the middle of two floating-point ones. The other maths functions are tested on special numbers, both ends of
what they take, and the numbers whose answers were measured furthest off, such as angles closest to a pole. Rounding a sum or a quotient is tested on answers at, beside and only just reaching each half, and a
column that is rounded before it divides on each of its values beside a finite number and NaN. A number
put in a bucket is tested on each bound, or the nearest its type has, and the next numbers either side. An exact column
beside one is tested on numbers next to the middle of two floating-point ones, where rounding twice shows. A length is tested on lists with NaN, infinity, NULL and both zeros, on sums and squares around both ends of
floating point, and on lists of 201 numbers in both orders. A product is also
tested on steps past both ends with a zero, infinity, NaN or an ordinary number before and after them. Nobody lists them, so none can be left out.

## Answers

`expressions` holds each expression run on the warehouse: its own SQL, and the SQL the writers made for
it. `columns` holds the types the columns had there, which the writers choose for another warehouse's whole
numbers. `inputs` is the position of its input rows in the file's `inputs`, and `answers` holds one answer for
each: text, `null`, or the kind of error. `statement` shows how the rows are given. An answer is only
used for the exact SQL and column types it was recorded with, so changing a recipe or a column type makes
its directions untested. `under_null` is what ClickHouse's `assumeNotNull` gave for every NULL in the
expression's columns. It must be 0 where `null` is `NULL or error`. A value that does not fit a column's type is an error of the test, never an answer.

The source warehouse's own number, or NULL, must be what the required operations give, worked out with exact
fractions and with any wrapping they name. PostgreSQL's divide is left out, as the values decide its decimals, unless it is inside a rounding.

A floating-point answer is compared to the last bit, zero's sign included, in the width of the source's
answer. NaN is the same as any other NaN. The source warehouse's own answer must also be what the required
operations give, worked out with exact fractions. NULL where it should fail is wrong,
unless a NULL on the other side of a step marked `hides` lets that failure go unnoticed, or the failure is a number too large beside a NULL.

## Progress

`make form-progress` fails on a wrong tree, a wrong answer, a feature no requirement covers or leaves
out in writing, or a `progress.toml` that is out of date. Its words:

- `read`: read as the required operation, with every required row answered by the real warehouse.
- `not_read`: the reader refused it.
- `exact`: every answer is the source warehouse's.
- `known_difference`: they differ only where the writer names an approved difference. A zero's sign on BigQuery counts here
  too, although strict allows it and no saved answer shows it.
- `overflow_differs`: the right answer has more digits than its type, or than the other warehouse,
  holds, and one warehouse fails where the other still returns it. No number is wrong. Such a direction is not exact, and the
  writer must name the difference. Naming one the answers never show changes nothing.
- `known_difference_and_overflow_differs`: both of the above.
- `kept_as_written`: a random number from a seed, on its own warehouse only. The SQL is the same call with the same seed, and the
  warehouse answered it with a number of the function's type and range. Nothing says which number is right, or that it
  comes back, so this is not `exact`.
- `refused`: the writer has no SQL for it.
- `not_tested`: an answer is missing. Never a pass.
- `wrong`: a tree or an answer that does not match.

A form is not finished until cases kept outside this repository pass too.

## Hidden cases

A reviewer keeps cases for types no requirement lists, in the requirements' own format, as `cases.toml`
in a directory outside the repository. `python -m scripts.check_hidden_cases <step> --form <form>
--private <directory>` has three steps:

1. `seal` adds random rows, writes them all to `sealed.json` and records that file's hash and the code's
   in `hidden/<form>.toml`. The file holds a random secret, so its hash gives nothing away.
2. `ask` writes `asked.json`: the SQL each warehouse must run, and on which rows. The answers go in
   `answers/<warehouse>.json`, in the format above.
3. `judge` compares them as `make form-progress` does and records the result, pass or fail. A pass needs
   every case read, with the source warehouse's own answer on every row. It prints where the form stands
   after that, and fails unless that is a pass.

Entries are only ever added. The last sealed cases decide: until they are judged, or once they fail, an
older pass does not count. `ask` and `judge` build the readers and writers from the commit checked out, from nothing. When the code changes, `judge` on the same directory renews a pass only if
every tree and all the SQL came out the same. Otherwise seal new cases. `make form-progress` shows where
each form stands and does not fail on it.

## Changing the list

`make form-list` fails when a catalogued feature has no place, a form has no feature or spelling
behind it, or the counts differ from `[totals]`. When a catalogue gains a feature, list or refuse it
here and change the totals in the same pull request. Every file here is protected
([Protected changes](../../docs/coverage.md#protected-changes)), so the change needs a reviewer's
approval.
