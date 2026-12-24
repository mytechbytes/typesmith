import { describe, expect, it } from "vitest";
import { refused } from "./modes";

describe("viewing mode", () => {
  it("refuses changes and anything it does not know", () => {
    for (const command of ["apply", "set_source", "history", "comment", "track", "table", "replace_text", "new_command"]) {
      expect(refused(command, true), command).toBe(true);
      expect(refused(command, false), command).toBe(false);
    }
  });

  it("allows reading, saving and exporting", () => {
    for (const command of ["render", "save", "export_document", "print_document", "find_text", "comments_list"]) {
      expect(refused(command, true), command).toBe(false);
    }
  });
});
