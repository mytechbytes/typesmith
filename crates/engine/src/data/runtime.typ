#let dc-walk(value, keys) = {
  for key in keys {
    value = if type(value) == dictionary { value.at(key, default: none) } else if type(value) == array and key.match(regex("^[0-9]{1,9}$")) != none { value.at(int(key), default: none) }
  }
  value
}
#let dc-look(path) = {
  let value = json(dc-file)
  let keys = path.split(".")
  if keys.first() not in value {
    for p in dc-params { if p.at(0) == path { return p.at(2) } }
  }
  dc-walk(value, keys)
}
#let dc-show(value, path) = {
  if type(value) in (str, int, float) { str(value) } else if type(value) == bool { if value { "Yes" } else { "No" } } else { "{{" + path + "}}" }
}
#let data-field(path) = dc-show(dc-look(path), path)
// A value and whether it needed a missing one. `auto` is missing, `none` wrong.
#let dc-wrap(v) = {
  if v == none { (auto, true) } else if type(v) in (int, float) { (float(v), false) } else if type(v) in (str, bool) { (v, false) } else { (none, false) }
}
#let dc-get(path) = dc-wrap(dc-look(path))
#let dc-lit(v) = (v, false)
#let dc-num(x) = if x == auto { 0.0 } else if type(x) == float { x }
#let dc-plain(x) = if calc.abs(x) < 1e15 and x == calc.trunc(x) { str(int(x)) } else { str(calc.round(x, digits: 10)) }
#let dc-str(x) = if x == auto { "" } else if type(x) == str { x } else if type(x) == float { dc-plain(x) } else if type(x) == bool { if x { "Yes" } else { "No" } }
#let dc-bool(x) = if x == auto { false } else if type(x) == bool { x }
#let dc-math(a, b, apply) = {
  let (x, y) = (dc-num(a.at(0)), dc-num(b.at(0)))
  (if x != none and y != none { apply(x, y) }, a.at(1) or b.at(1))
}
#let dc-add(a, b) = if type(a.at(0)) == str or type(b.at(0)) == str {
  let (x, y) = (dc-str(a.at(0)), dc-str(b.at(0)))
  (if x != none and y != none { x + y }, a.at(1) or b.at(1))
} else { dc-math(a, b, (x, y) => x + y) }
#let dc-sub(a, b) = dc-math(a, b, (x, y) => x - y)
#let dc-mul(a, b) = dc-math(a, b, (x, y) => x * y)
#let dc-div(a, b) = dc-math(a, b, (x, y) => if y != 0 { x / y })
#let dc-mod(a, b) = dc-math(a, b, (x, y) => if y != 0 { calc.rem(x, y) })
#let dc-neg(a) = dc-math((0.0, false), a, (x, y) => x - y)
#let dc-same(a, b) = {
  let (x, y) = (a.at(0), b.at(0))
  let pair = if type(x) == str or type(y) == str { (dc-str(x), dc-str(y)) } else if type(x) == bool or type(y) == bool { (dc-bool(x), dc-bool(y)) } else { (dc-num(x), dc-num(y)) }
  if none not in pair { pair }
}
#let dc-compare(a, b, test) = {
  let pair = dc-same(a, b)
  (if pair != none and type(pair.at(0)) != bool { test(pair.at(0), pair.at(1)) }, a.at(1) or b.at(1))
}
#let dc-eq(a, b) = { let pair = dc-same(a, b); (if pair != none { pair.at(0) == pair.at(1) }, a.at(1) or b.at(1)) }
#let dc-ne(a, b) = { let pair = dc-same(a, b); (if pair != none { pair.at(0) != pair.at(1) }, a.at(1) or b.at(1)) }
#let dc-lt(a, b) = dc-compare(a, b, (x, y) => x < y)
#let dc-le(a, b) = dc-compare(a, b, (x, y) => x <= y)
#let dc-gt(a, b) = dc-compare(a, b, (x, y) => x > y)
#let dc-ge(a, b) = dc-compare(a, b, (x, y) => x >= y)
#let dc-logic(a, b, test) = {
  let (x, y) = (dc-bool(a.at(0)), dc-bool(b.at(0)))
  (if x != none and y != none { test(x, y) }, a.at(1) or b.at(1))
}
#let dc-and(a, b) = dc-logic(a, b, (x, y) => x and y)
#let dc-or(a, b) = dc-logic(a, b, (x, y) => x or y)
#let dc-not(a) = { let x = dc-bool(a.at(0)); (if x != none { not x }, a.at(1)) }
#let dc-if(c, a, b) = {
  let test = dc-bool(c.at(0))
  if test == none { (none, c.at(1)) } else { let p = if test { a } else { b }; (p.at(0), c.at(1) or p.at(1)) }
}
#let dc-default(a, b) = if a.at(0) == auto { b } else { a }
// Halves go away from zero, allowing for how binary fractions fall short.
#let dc-units(x, digits) = {
  let scaled = calc.abs(x) * calc.pow(10.0, digits)
  if scaled < 1e15 { int(calc.floor(scaled + 0.5 + calc.max(1e-9, scaled * 4e-16))) }
}
#let dc-places(d) = if type(d) == float and d >= 0 and d <= 6 { int(d) }
#let dc-round(a, d) = {
  let (x, digits) = (dc-num(a.at(0)), dc-places(d.at(0)))
  if x == none or digits == none { return (none, a.at(1)) }
  let units = dc-units(x, digits)
  (if units != none { units / calc.pow(10.0, digits) * if x < 0 { -1.0 } else { 1.0 } }, a.at(1))
}
// Indian grouping: the last three digits, then pairs.
#let dc-grouped(a, d, symbol) = {
  let (x, digits) = (dc-num(a.at(0)), dc-places(d.at(0)))
  if x == none or digits == none { return (none, a.at(1)) }
  let units = dc-units(x, digits)
  if units == none { return (none, a.at(1)) }
  let all = str(units)
  while all.len() <= digits { all = "0" + all }
  let whole = all.slice(0, all.len() - digits)
  let out = whole.slice(calc.max(0, whole.len() - 3))
  let rest = whole.slice(0, calc.max(0, whole.len() - 3))
  while rest != "" {
    out = rest.slice(calc.max(0, rest.len() - 2)) + "," + out
    rest = rest.slice(0, calc.max(0, rest.len() - 2))
  }
  if digits > 0 { out += "." + all.slice(all.len() - digits) }
  ((if x < 0 and units > 0 { "-" } else { "" }) + symbol + out, a.at(1))
}
#let dc-inr(a, d) = dc-grouped(a, d, "₹")
#let dc-number(a, d) = dc-grouped(a, d, "")
// A date written as 2026-12-23.
#let dc-day(x) = {
  if type(x) != str or x.match(regex("^[0-9]{4}-[0-9]{2}-[0-9]{2}$")) == none { return }
  let (y, m, d) = x.split("-").map(int)
  let leap = calc.rem(y, 4) == 0 and (calc.rem(y, 100) != 0 or calc.rem(y, 400) == 0)
  let days = (31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31)
  if m >= 1 and m <= 12 and d >= 1 and d <= days.at(m - 1) { datetime(year: y, month: m, day: d) }
}
#let dc-date(a, f) = {
  if a.at(0) == auto { return ("", true) }
  let (day, format) = (dc-day(a.at(0)), f.at(0))
  if day == none or type(format) != str { return (none, a.at(1)) }
  let two(n) = if n < 10 { "0" + str(n) } else { str(n) }
  let months = ("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
  (format.replace("yyyy", str(day.year())).replace("mmm", months.at(day.month() - 1)).replace("mm", two(day.month())).replace("dd", two(day.day())), a.at(1))
}
#let dc-days(a, b) = {
  let (x, y) = (dc-day(a.at(0)), dc-day(b.at(0)))
  let missing = a.at(1) or b.at(1)
  if a.at(0) == auto or b.at(0) == auto { (auto, missing) } else { (if x != none and y != none { float((y - x).days()) }, missing) }
}
#let dc-adddays(a, n) = {
  let (day, count) = (dc-day(a.at(0)), dc-num(n.at(0)))
  let missing = a.at(1) or n.at(1)
  if a.at(0) == auto { return (auto, missing) }
  if day == none or count == none or calc.abs(count) > 100000 { return (none, missing) }
  ((day + duration(days: int(count))).display("[year]-[month]-[day]"), missing)
}
#let dc-text(a, apply) = { let x = dc-str(a.at(0)); (if x != none { apply(x) }, a.at(1)) }
#let dc-upper(a) = dc-text(a, upper)
#let dc-lower(a) = dc-text(a, lower)
#let dc-trim(a) = dc-text(a, x => x.trim())
#let data-calc(formula, result) = {
  let (value, missing) = result
  if value == none { return "{{" + formula + "}}" }
  let shown = if value == auto { "0" } else if type(value) == str { value } else { dc-str(value) }
  if missing and dc-mark { shown + "*" } else { shown }
}
// A name as seen from a repeating row.
#let dc-within(scope, path) = {
  let keys = path.split(".")
  let head = keys.first()
  if head == "item" { dc-walk(scope.item, keys.slice(1)) } else if path == "index" { scope.index } else if head == "group" or head == "parent" {
    if keys.len() == 2 and keys.last() == "key" { scope.at(head) }
  } else { dc-look(path) }
}
#let dc-agg(kind, list, each, scope: none) = {
  let items = if kind == "running" { if scope != none { scope.seen } } else if scope != none and list == "group" { scope.members } else if scope != none and list.starts-with("item.") { dc-within(scope, list) } else { dc-look(list) }
  if items == none { return if kind == "running" { (none, false) } else { (auto, true) } }
  if type(items) != array { return (none, false) }
  if kind == "count" { return (float(items.len()), false) }
  let results = items.map(item => each(path => dc-wrap(dc-within((item: item, index: none, group: none, parent: none), path))))
  let missing = results.any(r => r.at(1))
  let numbers = results.map(r => dc-num(r.at(0)))
  if none in numbers { return (none, missing) }
  if numbers.len() == 0 { return (0.0, false) }
  let value = if kind == "avg" { numbers.sum() / numbers.len() } else if kind == "min" { calc.min(..numbers) } else if kind == "max" { calc.max(..numbers) } else { numbers.sum() }
  (value, missing)
}
// Items gathered by the value of a field, in the order each first appears.
#let dc-grouped-by(items, field) = {
  let (keys, sets) = ((), ())
  for item in items {
    let key = dc-walk(item, field.split("."))
    let at = keys.position(k => k == key)
    if at == none {
      keys.push(key)
      sets.push((item,))
    } else { sets.at(at).push(item) }
  }
  keys.zip(sets)
}
// The cells of a table's repeating rows.
#let dc-rows(list, by: (), columns: 1, empty: [], head1: none, head2: none, row: none, foot1: none, foot2: none) = {
  let items = dc-look(list)
  if type(items) != array or items.len() == 0 { return (table.cell(colspan: columns, empty),) }
  let make(part, scope) = if part == none { () } else {
    part(path => dc-show(dc-within(scope, path), path), path => dc-wrap(dc-within(scope, path)), dc-agg.with(scope: scope))
  }
  let cells = ()
  let seen = ()
  let outer = if by.len() == 0 { ((none, items),) } else { dc-grouped-by(items, by.at(0)) }
  for (first, subset) in outer {
    let inner = if by.len() < 2 { ((first, subset),) } else { dc-grouped-by(subset, by.at(1)) }
    let whole = (item: subset.first(), index: none, group: first, parent: none, members: subset, seen: none)
    if by.len() > 0 { cells += make(head1, whole) }
    for (key, members) in inner {
      let parent = if by.len() > 1 { first }
      let part = (item: members.first(), index: none, group: key, parent: parent, members: members, seen: none)
      if by.len() > 1 { cells += make(head2, part) }
      for item in members {
        seen.push(item)
        cells += make(row, (item: item, index: seen.len(), group: key, parent: parent, members: members, seen: seen))
      }
      if by.len() > 1 { cells += make(foot2, part) }
    }
    if by.len() > 0 { cells += make(foot1, whole) }
  }
  cells
}
// How many rows those are, for shading every other one.
#let dc-count(list, by, extra, hidden: none) = {
  let items = dc-look(list)
  if type(items) != array or items.len() == 0 { return 1 }
  let count = items.len()
  if hidden != none {
    count -= items.filter(item => hidden(path => dc-wrap(dc-within((item: item, index: none, group: none, parent: none), path)))).len()
  }
  if by.len() > 0 {
    let outer = dc-grouped-by(items, by.at(0))
    count += outer.len() * extra.at(0)
    if by.len() > 1 {
      for (_, subset) in outer { count += dc-grouped-by(subset, by.at(1)).len() * extra.at(1) }
    }
  }
  count
}
// Conditions: a formula that must come to yes.
#let dc-when(formula, result) = result.at(0) == true
#let dc-hide(hidden, cells) = if hidden { () } else { cells }
#let dc-only(shown, body) = if shown { body }
// QR codes and barcodes, drawn by the package in the tiaoma folder.
#let dc-code(marker, kind, formula, result, width, height) = {
  import "tiaoma/lib.typ": code128, qrcode
  let value = dc-str(result.at(0))
  let usable = value != none and value != "" and value.len() <= 1000 and (kind != "code128" or value.match(regex("^[ -~]{1,80}$")) != none)
  box(width: width, height: height, {
    place(top + left, marker)
    place(top + left, if not usable {
      rect(width: width, height: height, stroke: (paint: gray, dash: "dashed"))
    } else if kind == "qr" {
      qrcode(value, width: width, height: height, fit: "contain")
    } else {
      code128(value, width: width, height: height, fit: "stretch")
    })
  })
}
// An amount written out in the Indian way.
#let dc-spell(n) = {
  let ones = ("", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Eleven", "Twelve", "Thirteen", "Fourteen", "Fifteen", "Sixteen", "Seventeen", "Eighteen", "Nineteen")
  let tens = ("", "", "Twenty", "Thirty", "Forty", "Fifty", "Sixty", "Seventy", "Eighty", "Ninety")
  let words = ()
  if n >= 10000000 {
    words.push(dc-spell(calc.quo(n, 10000000)) + " Crore")
    n = calc.rem(n, 10000000)
  }
  for (size, name) in ((100000, " Lakh"), (1000, " Thousand"), (100, " Hundred")) {
    if n >= size {
      words.push(dc-spell(calc.quo(n, size)) + name)
      n = calc.rem(n, size)
    }
  }
  if n >= 20 {
    words.push(tens.at(calc.quo(n, 10)))
    n = calc.rem(n, 10)
  }
  if n > 0 { words.push(ones.at(n)) }
  words.join(" ")
}
#let dc-words(a) = {
  let x = dc-num(a.at(0))
  let paise = if x != none and x >= 0 { dc-units(x, 2) }
  if paise == none { return (none, a.at(1)) }
  let (rupees, rest) = (calc.quo(paise, 100), calc.rem(paise, 100))
  let out = (if rupees == 0 { "Zero" } else { dc-spell(rupees) }) + " Rupees"
  if rest > 0 { out += " and " + dc-spell(rest) + " Paise" }
  (out + " Only", a.at(1))
}
// Tax worked out on the total of each rate, rounded to the paisa, then added.
// `parts` is 2 for each half of CGST and SGST, and 1 for IGST.
#let dc-tax(list, taxable, rate, parts) = {
  let items = dc-look(list)
  if items == none { return (auto, true) }
  if type(items) != array { return (none, false) }
  let (rates, sums, missing) = ((), (), false)
  for item in items {
    let get = path => dc-wrap(dc-within((item: item, index: none, group: none, parent: none), path))
    let (value, percent) = (taxable(get), rate(get))
    missing = missing or value.at(1) or percent.at(1)
    let (value, percent) = (dc-num(value.at(0)), dc-num(percent.at(0)))
    if value == none or percent == none { return (none, missing) }
    let at = rates.position(r => r == percent)
    if at == none {
      rates.push(percent)
      sums.push(value)
    } else { sums.at(at) += value }
  }
  let share = dc-num(parts.at(0))
  if share == none or share == 0 { return (none, missing) }
  let paise = 0
  for (percent, sum) in rates.zip(sums) {
    let tax = sum * percent / 100 / share
    paise += dc-units(tax, 2) * if tax < 0 { -1 } else { 1 }
  }
  (paise / 100, missing)
}
