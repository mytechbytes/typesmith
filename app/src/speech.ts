/** Reading the text out with the system's voice. */

const LANGUAGES: Record<string, string> = {
  british: "en-GB",
  american: "en-US",
  canadian: "en-CA",
  australian: "en-AU",
  indian: "en-IN",
};

/**
 * The text in pieces short enough to be spoken whole: by paragraph, and long
 * paragraphs by sentence. Some voices stop part way through a long piece.
 */
export function pieces(text: string, longest = 200): string[] {
  return text
    .split(/\n+/)
    .flatMap((paragraph) => {
      const out: string[] = [];
      for (const sentence of paragraph.split(/(?<=[.!?।])\s+/)) {
        const last = out[out.length - 1];
        if (last !== undefined && last.length + sentence.length < longest) out[out.length - 1] = `${last} ${sentence}`;
        else out.push(sentence);
      }
      return out;
    })
    .map((piece) => piece.trim())
    .filter(Boolean);
}

/** The chosen English for Latin text; other scripts are left to the system. */
export const languageOf = (piece: string, dialect: string) =>
  /[^\p{Script=Latin}\p{Script=Common}\p{Script=Inherited}]/u.test(piece) ? "" : (LANGUAGES[dialect] ?? "en-GB");

/** Speaks the text, and calls `done` once, when it ends or cannot go on. */
export function speak(text: string, dialect: string, done: () => void): void {
  const voice = window.speechSynthesis;
  voice.cancel();
  const all = pieces(text).map((piece) => {
    const said = new SpeechSynthesisUtterance(piece);
    said.lang = languageOf(piece, dialect);
    return said;
  });
  const last = all[all.length - 1];
  if (!last) return done();
  last.onend = done;
  last.onerror = done;
  for (const said of all) voice.speak(said);
}

export const hush = () => window.speechSynthesis?.cancel();
