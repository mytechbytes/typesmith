#set page(paper: "a4", margin: 1.6cm)

= Tax Invoice

#table(
  columns: (1fr, 1fr),
  inset: 4pt,
  stroke: none,
  [*{{seller.name}}*], [Invoice no. {{invoice.number}}],
  [{{seller.address}}], [Date {{date(invoice.date)}}],
  [GSTIN {{seller.gstin}}], [Due {{date(invoice.due)}}],
  [State: {{seller.state}}], [],
)

*Bill to:* {{buyer.name}}, {{buyer.address}} \
GSTIN {{buyer.gstin}}, State: {{buyer.state}}

#table(
  columns: (auto, 1fr, auto, auto, auto, auto, auto),
  inset: 5pt,
  table.header(
    [*No.*], [*Description*], [*HSN*], [*Qty*], [*Rate*], [*GST %*], [*Amount*],
  ),
  [{{index}}], [{{item.name}}], [{{item.hsn}}], [{{item.qty}}], [{{inr(item.rate)}}], [{{item.gst}}], [{{inr(item.qty * item.rate)}}],
  table.footer(
    repeat: false,
    table.cell(colspan: 6)[Taxable value], [{{inr(TAXABLE)}}],
    table.cell(colspan: 6)[CGST], [{{inr(HALF)}}],
    table.cell(colspan: 6)[SGST], [{{inr(HALF)}}],
    table.cell(colspan: 6)[IGST], [{{inr(WHOLE)}}],
    table.cell(colspan: 6)[Round off], [{{inr(round(EXACT, 0) - (EXACT))}}],
    table.cell(colspan: 6)[*Total*], [*{{inr(round(EXACT, 0))}}*],
  ),
)

*Amount in words:* {{words(round(EXACT, 0))}}

== HSN summary

#table(
  columns: (1fr, 1fr, auto, 1fr),
  inset: 5pt,
  table.header(
    [*HSN*], [*Taxable value*], [*GST %*], [*Tax*],
  ),
  [], [], [], [],
)

Scan to pay by UPI:

<<qr>>
