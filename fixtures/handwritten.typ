// A handwritten file. Editing a paragraph must leave everything else as it is.
#set page(paper: "a5", margin: 18mm)
#set text(size: 11pt)
#let  total(rate, qty) = rate * qty

= Quotation

Thank you for your enquiry. We are pleased to quote as follows.

नमस्ते। यह एक परीक्षण अनुच्छेद है।

Amount payable: #total(250, 4)

#table(columns: (1fr, auto), [Item], [Rate], [Service], [250])
