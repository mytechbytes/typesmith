// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { fromHtml, toHtml, toText, type Block } from "./clipboard";

const blocks: Block[] = [
  { kind: "heading", level: 2, runs: [{ text: "Terms & <conditions>" }] },
  { kind: "paragraph", runs: [{ text: "See " }, { text: "this", bold: true, italic: true }, { text: "\nnow" }] },
  { kind: "bullet", runs: [{ text: "one", underline: true }] },
  { kind: "bullet", runs: [{ text: "site", link: "https://x.test/?a=1&b=2" }] },
  { kind: "number", runs: [{ text: "two" }] },
];

describe("clipboard", () => {
  it("survives a round trip through HTML", () => {
    expect(fromHtml(toHtml(blocks))).toEqual(blocks);
  });

  it("keeps other formatting inside TypeSmith", () => {
    const styled: Block[] = [
      { kind: "paragraph", runs: [{ text: "big", styles: { size: "20", fill: "#ff0000", font: "Noto Sans", strike: "" } }] },
    ];
    expect(fromHtml(toHtml(styled))).toEqual(styled);
  });

  it("writes readable plain text", () => {
    expect(toText(blocks)).toBe("Terms & <conditions>\n\nSee this\nnow\n\n• one\n• site\n- two");
  });

  it("reads Word and web page markup", () => {
    const html = `<html><head><style>p{}</style></head><body>
      <b style="font-weight:normal"><p><span style="font-weight:700">Bold</span> and plain</p></b>
      <p style="mso-list:l0 level1 lfo1"><span style="mso-list:Ignore">1.</span> First</p>
      <script>bad()</script><a href="javascript:bad()">safe</a></body></html>`;
    expect(fromHtml(html)).toEqual([
      { kind: "paragraph", runs: [{ text: "Bold", bold: true }, { text: " and plain", bold: false }] },
      { kind: "number", runs: [{ text: "First" }] },
      { kind: "paragraph", runs: [{ text: "safe" }] },
    ]);
  });
});
