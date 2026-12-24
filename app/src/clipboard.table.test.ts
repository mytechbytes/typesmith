// @vitest-environment happy-dom
import { expect, it } from "vitest";
import { cellsToPaste, clipFromHtml, clipFromText, clipHtml, clipText, type TableClip } from "./clipboard";

// As LibreOffice Calc writes it.
const calc = `<table cellspacing="0" border="0">
	<colgroup span="3" width="85"></colgroup>
	<tr>
		<td colspan=3 height="17" align="center" valign=bottom bgcolor="#FFFF00"><b><font face="Times New Roman">Stock list</font></b></td>
		</tr>
	<tr>
		<td height="17" align="left" valign=bottom><i><font face="Times New Roman">Item</font></i></td>
		<td align="right" valign=bottom><font face="Times New Roman" color="#FF0000">Qty</font></td>
		<td align="left" valign=middle><font face="Times New Roman">Price</font></td>
	</tr>
	<tr>
		<td rowspan=2 height="34" align="left" valign=bottom><font face="Times New Roman">Pen</font></td>
		<td align="right" valign=bottom sdval="10" sdnum="1033;"><font face="Times New Roman">10</font></td>
		<td align="right" valign=bottom sdval="1234.5" sdnum="1033;"><font face="Times New Roman">1234.5</font></td>
	</tr>
	<tr>
		<td align="right" valign=bottom sdval="2" sdnum="1033;"><font face="Times New Roman">2</font></td>
		<td align="right" valign=bottom sdval="9" sdnum="1033;"><font face="Times New Roman">9</font></td>
	</tr>
</table>`;

const text = (clip: TableClip) => clip.cells.map((c) => c.blocks.map((b) => b.runs.map((r) => r.text).join("")).join("\n"));

it("reads a LibreOffice table with merges, fills and font formatting", () => {
  const clip = clipFromHtml(calc)!;
  expect([clip.rows, clip.columns]).toEqual([4, 3]);
  expect(text(clip)).toEqual(["Stock list", "Item", "Qty", "Price", "Pen", "10", "1234.5", "2", "9"]);
  expect(clip.cells[0]).toMatchObject({ columns: 3, fill: "#ffff00", align: "center", vertical: null });
  expect(clip.cells[0].blocks[0].runs[0].bold).toBe(true);
  expect(clip.cells[1]).toMatchObject({ align: null, fill: null });
  expect(clip.cells[1].blocks[0].runs[0].italic).toBe(true);
  expect(clip.cells[2].blocks[0].runs[0].styles).toEqual({ fill: "#ff0000" });
  expect(clip.cells[3].vertical).toBe("horizon");
  expect(clip.cells[4].rows).toBe(2);
});

it("reads formatting that a spreadsheet states in a style sheet", () => {
  const clip = clipFromHtml(
    "<style><!--.xl65{background:#00B050;border-bottom:.5pt solid windowtext;font-weight:700;text-align:right}--></style>" +
      "<table><tr><td class=xl65>5</td><td>6</td></tr></table>",
  )!;
  expect(clip.cells[0]).toMatchObject({ fill: "#00b050", align: "right" });
  expect(clip.cells[0].borders).toEqual({ bottom: { width: 0.5, color: "#000000", style: "solid" } });
  expect(clip.cells[0].blocks[0].runs[0].bold).toBe(true);
});

it("reads tab-separated text with quoted values", () => {
  const clip = clipFromText('a\t"two\nlines"\n"say ""hi"""\t\n')!;
  expect([clip.rows, clip.columns]).toEqual([2, 2]);
  expect(text(clip)).toEqual(["a", "two\nlines", 'say "hi"', ""]);
  expect(clipText(clip)).toBe('a\t"two\nlines"\n"say ""hi"""\t');
});

it("gets its own cells back unchanged", () => {
  const clip = clipFromHtml(calc)!;
  expect(clipFromHtml(clipHtml(clip))).toEqual(clip);
});

it("leaves ordinary text and single cells to the text paste", () => {
  expect(cellsToPaste("<p>before</p><table><tr><td>1</td><td>2</td></tr></table>", "x\ty", false)).toBeNull();
  expect(cellsToPaste("<table><tr><td>1</td></tr></table>", "1", false)).toBeNull();
  expect(cellsToPaste("<table><tr><td>1</td></tr></table>", "1", true)).not.toBeNull();
  expect(cellsToPaste("", "plain words", true)).toBeNull();
});
