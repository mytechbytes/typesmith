// Charts and subreports for TypeSmith reports. Plain Typst: no packages.

#let colours = (
  rgb("#4f46e5"), rgb("#0d9488"), rgb("#d97706"), rgb("#db2777"),
  rgb("#2563eb"), rgb("#65a30d"), rgb("#7c3aed"), rgb("#dc2626"),
)

#let as-number(value) = {
  if type(value) in (int, float) { float(value) } else if type(value) == str and value.trim().match(regex("^-?[0-9]+(\.[0-9]+)?$")) != none { float(value.trim()) } else { 0.0 }
}

#let as-text(value) = if value == none { "" } else { str(value) }

#let as-list(value) = if type(value) == array { value } else { () }

// The labels and numbers of a list of rows.
#let points(rows, label, value) = {
  let found = as-list(rows).filter(row => type(row) == dictionary)
  found.map(row => (
    label: as-text(row.at(label, default: none)),
    value: as-number(row.at(value, default: none)),
  ))
}

#let shown(number) = {
  let rounded = calc.round(number, digits: 2)
  if calc.abs(rounded) < 1e15 and rounded == calc.trunc(rounded) { str(int(rounded)) } else { str(rounded) }
}

// A step between grid lines that reads well: 1, 2 or 5 times a power of ten.
#let step-for(span) = {
  let rough = span / 4
  let size = calc.pow(10.0, calc.floor(calc.log(rough)))
  let lead = rough / size
  size * if lead <= 1 { 1 } else if lead <= 2 { 2 } else if lead <= 5 { 5 } else { 10 }
}

#let heading-of(title) = if title != none {
  block(below: 0.6em, text(weight: "bold", title))
}

#let nothing = block(inset: 1em, text(fill: gray, "No data to chart"))

// Axis, grid and labels; `marks` draws the values into the plotting area.
#let framed(data, height, title, marks) = layout(size => {
  let values = data.map(p => p.value)
  let low = calc.min(0.0, ..values)
  let high = calc.max(0.0, ..values)
  if high == low { high = low + 1.0 }
  let step = step-for(high - low)
  let bottom = calc.floor(low / step) * step
  let top-value = calc.ceil(high / step) * step
  let lines = range(0, int(calc.round((top-value - bottom) / step)) + 1).map(i => bottom + i * step)
  let gutter = calc.max(..lines.map(v => measure(text(size: 8pt, shown(v))).width)) + 6pt
  let wide = size.width - gutter
  let slot = wide / data.len()
  let y(v) = height * (top-value - v) / (top-value - bottom)
  block(breakable: false, width: 100%, {
    heading-of(title)
    block(width: 100%, height: height, above: 10pt, below: 4pt, {
      for v in lines {
        place(dx: gutter, dy: y(v), line(length: wide, stroke: 0.4pt + luma(if v == 0 { 90 } else { 215 })))
        place(dx: 0pt, dy: y(v) - 4pt, box(width: gutter - 6pt, align(right, text(size: 8pt, fill: luma(90), shown(v)))))
      }
      marks(gutter, slot, y)
    })
    grid(
      columns: (gutter,) + (slot,) * data.len(),
      [], ..data.map(p => align(center, pad(x: 1pt, text(size: 8pt, p.label)))),
    )
  })
})

#let bar-chart(rows, label: "label", value: "value", title: none, height: 5cm, colour: colours.first(), values: true) = {
  let data = points(rows, label, value)
  if data.len() == 0 { return nothing }
  framed(data, height, title, (gutter, slot, y) => {
    for (i, p) in data.enumerate() {
      let x = gutter + slot * i + slot * 0.18
      let top = calc.min(y(p.value), y(0.0))
      place(dx: x, dy: top, rect(width: slot * 0.64, height: calc.abs(y(0.0) - y(p.value)), fill: colour, stroke: none))
      if values {
        place(dx: gutter + slot * i, dy: if p.value < 0 { y(p.value) + 2pt } else { top - 10pt }, box(width: slot, align(center, text(size: 7pt, shown(p.value)))))
      }
    }
  })
}

#let line-chart(rows, label: "label", value: "value", title: none, height: 5cm, colour: colours.first(), values: false) = {
  let data = points(rows, label, value)
  if data.len() == 0 { return nothing }
  framed(data, height, title, (gutter, slot, y) => {
    let at = data.enumerate().map(((i, p)) => (gutter + slot * (i + 0.5), y(p.value)))
    for i in range(1, at.len()) {
      place(line(start: at.at(i - 1), end: at.at(i), stroke: 1.5pt + colour))
    }
    for (i, p) in data.enumerate() {
      let (x, up) = at.at(i)
      place(dx: x - 2pt, dy: up - 2pt, circle(radius: 2pt, fill: colour, stroke: none))
      if values {
        place(dx: gutter + slot * i, dy: if p.value < 0 { up + 4pt } else { up - 12pt }, box(width: slot, align(center, text(size: 7pt, shown(p.value)))))
      }
    }
  })
}

// Values of zero or less have no slice.
#let pie-chart(rows, label: "label", value: "value", title: none, size: 4.5cm) = {
  let data = points(rows, label, value).filter(p => p.value > 0)
  if data.len() == 0 { return nothing }
  let total = data.map(p => p.value).sum()
  let radius = size / 2
  let around(turn) = (radius + radius * calc.sin(turn * 360deg), radius - radius * calc.cos(turn * 360deg))
  let start = 0.0
  let slices = ()
  for (i, p) in data.enumerate() {
    let share = p.value / total
    let fill = colours.at(calc.rem(i, colours.len()))
    let steps = calc.max(2, int(calc.ceil(share * 120)))
    let arc = range(0, steps + 1).map(n => around(start + share * n / steps))
    slices.push(if data.len() == 1 {
      circle(radius: radius, fill: fill, stroke: none)
    } else {
      polygon(fill: fill, stroke: 0.6pt + white, (radius, radius), ..arc)
    })
    start += share
  }
  block(breakable: false, width: 100%, {
    heading-of(title)
    grid(
      columns: (size, 1fr),
      column-gutter: 1cm,
      align: horizon,
      box(width: size, height: size, for slice in slices { place(top + left, slice) }),
      grid(
        columns: (auto, auto, auto, auto),
        column-gutter: 8pt,
        row-gutter: 6pt,
        align: (horizon, left, right, right),
        ..data.enumerate().map(((i, p)) => (
          box(width: 8pt, height: 8pt, fill: colours.at(calc.rem(i, colours.len()))),
          text(size: 9pt, p.label),
          text(size: 9pt, shown(p.value)),
          text(size: 9pt, fill: luma(90), shown(p.value / total * 100) + "%"),
        )).flatten(),
      ),
    )
  })
}

// Repeats `body(parent, lines)` for every parent, with the lines whose
// `match` column equals the parent's `key` column.
#let subreport(parents, lines, key: "id", match: auto, empty: none, body) = {
  let column = if match == auto { key } else { match }
  let found = (:)
  for row in as-list(lines) {
    let at = repr(as-text(row.at(column, default: none)))
    found.insert(at, found.at(at, default: ()) + (row,))
  }
  let parents = as-list(parents)
  if parents.len() == 0 { return empty }
  for parent in parents {
    let at = repr(as-text(parent.at(key, default: none)))
    body(parent, found.at(at, default: ()))
  }
}
