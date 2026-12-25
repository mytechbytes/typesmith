import { expect, test } from "vitest";
import { paramValues, templateName } from "./PublishDialog";

test("a file name is made fit to be a template name", () => {
  expect(templateName("GST invoice (final)")).toBe("GST-invoice-final");
});

test("typed parameters are sent as their types", () => {
  const params = [
    { name: "no", type: "text" as const, required: true },
    { name: "rate", type: "number" as const, required: false },
    { name: "paid", type: "boolean" as const, required: false },
    { name: "on", type: "date" as const, required: false },
  ];
  expect(paramValues(params, { no: " 007 ", rate: "18", paid: "false", on: "" })).toEqual({ no: "007", rate: 18, paid: false });
  // What is not a number is sent as typed, for the server to say what is wrong.
  expect(paramValues(params, { rate: "x" })).toEqual({ rate: "x" });
});
