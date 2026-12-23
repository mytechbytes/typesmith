/**
 * The engine counts UTF-8 bytes in the stored text. The source editor counts
 * UTF-16 units and treats `\r\n` as one character.
 */
const encoder = new TextEncoder();
const decoder = new TextDecoder();

export function toEditor(text: string, byte: number): number {
  const before = decoder.decode(encoder.encode(text).slice(0, byte));
  return before.replaceAll("\r\n", "\n").length;
}

export function fromEditor(text: string, position: number): number {
  let seen = 0;
  let index = 0;
  while (index < text.length && seen < position) {
    index += text.startsWith("\r\n", index) ? 2 : 1;
    seen += 1;
  }
  return encoder.encode(text.slice(0, index)).length;
}

/** The editor position of a 1-based line and character column. */
export function atLine(lines: string[], line: number, column: number): number {
  const before = lines.slice(0, line - 1).reduce((sum, l) => sum + l.length + 1, 0);
  return before + Array.from(lines[line - 1] ?? "").slice(0, column - 1).join("").length;
}
