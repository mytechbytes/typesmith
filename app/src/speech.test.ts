import { describe, expect, it } from "vitest";
import { languageOf, pieces } from "./speech";

describe("reading aloud", () => {
  it("speaks by paragraph, and long ones by sentence", () => {
    expect(pieces("One. Two.\n\nThree")).toEqual(["One. Two.", "Three"]);
    expect(pieces("First sentence here. Second one.", 20)).toEqual(["First sentence here.", "Second one."]);
    expect(pieces("  \n\n ")).toEqual([]);
  });

  it("leaves the voice of other scripts to the system", () => {
    expect(languageOf("Total: ₹5, café.", "indian")).toBe("en-IN");
    expect(languageOf("नमस्ते", "indian")).toBe("");
  });
});
