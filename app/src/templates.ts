export interface Template {
  name: string;
  version: string;
  license: string;
  description: string;
}

/** Always offered. The Universe ones stay at the versions tried here. */
export const FEATURED = [
  { id: "gst-invoice", title: "GST invoice", detail: "Built in", about: "A sample with made-up details; needs no download." },
  { id: "@preview/invoice-pro:0.6.0", title: "invoice-pro", detail: "0.6.0 · MIT", about: "Invoices with optional e-invoice data." },
  { id: "@preview/basic-report:0.5.0", title: "basic-report", detail: "0.5.0 · MIT", about: "A simple report with a title page." },
];

/** Templates holding every word typed, those named after it first. */
export function searchTemplates(all: Template[], query: string, limit = 50) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const matches = all.filter((t) => {
    const text = `${t.name} ${t.description}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
  const named = (t: Template) => (words.every((word) => t.name.includes(word)) ? 0 : 1);
  matches.sort((a, b) => named(a) - named(b));
  return { shown: matches.slice(0, limit), more: Math.max(0, matches.length - limit) };
}
