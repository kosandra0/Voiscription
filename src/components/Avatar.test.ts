import { describe, expect, it } from "vitest";
import { initialOf } from "./Avatar";

describe("initialOf", () => {
  it("uses the first letter of the name, in capitals", () => {
    expect(initialOf("asha")).toBe("A");
    expect(initialOf("  ravi kumar ")).toBe("R");
  });
  it("falls back to V when there is no name", () => {
    expect(initialOf("")).toBe("V");
    expect(initialOf("   ")).toBe("V");
  });
  it("keeps a letter outside the Latin alphabet whole", () => {
    expect(initialOf("आशा")).toBe("आ");
    expect(initialOf("😀 Sam")).toBe("😀");
  });
});
