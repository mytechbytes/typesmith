// For the database `billing`.
db.invoices.insertOne({ no: "A-1", customer_id: 7, total: Decimal128("90501.00"), issued: ISODate("2026-12-26T00:00:00Z"), note: null });
db.items.insertMany([
  { customer_id: 7, name: "Paper", amount: 500.5 },
  { customer_id: 7, name: "Ink", amount: 90000.5 },
  { customer_id: 7, name: "Free", amount: 0 },
  { customer_id: 8, name: "Other", amount: 9 },
]);
