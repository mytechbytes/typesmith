import { describe, expect, it } from "vitest";
import { blank, dataKey, parseHeaders, secretLabel, writeHeaders } from "./connections";

describe("connections", () => {
  it("reads and writes headers", () => {
    const headers = parseHeaders("Accept-Language: en\nX-Time: 10:30\nno colon\n: none\n");
    expect(headers).toEqual({ "Accept-Language": "en", "X-Time": "10:30" });
    expect(parseHeaders(writeHeaders(headers))).toEqual(headers);
  });

  it("asks for a secret only where one is used", () => {
    expect(secretLabel(blank("json"))).toBeNull();
    expect(secretLabel(blank("rest"))).toBeNull();
    expect(secretLabel(blank("postgres"))).toBe("Password");
  });

  it("makes a data name", () => {
    expect(dataKey("sales-2026 (old)")).toBe("sales_2026_old_");
  });
});
