import { describe, expect, it } from "vitest";
import { restoredNotice, unconnected } from "./cloud";

describe("unconnected", () => {
  it("offers every service when none is connected", () => {
    expect(unconnected([]).map((p) => p.id)).toEqual(["google", "github", "discord", "spotify"]);
  });
  it("does not offer a service that already opens the account", () => {
    const ids = unconnected([{ provider: "google" }, { provider: "github" }, { provider: "discord" }]).map((p) => p.id);
    expect(ids).toEqual(["spotify"]);
  });
  it("an email sign-in does not hide any service", () => {
    expect(unconnected([{ provider: "email" }])).toHaveLength(4);
  });
  it("offers nothing when all four are connected", () => {
    expect(unconnected(["google", "github", "discord", "spotify"].map((provider) => ({ provider })))).toEqual([]);
  });
});

describe("restoredNotice", () => {
  it("tells the person when their data came back", () => {
    expect(restoredNotice("restored")).toMatch(/back on this PC/);
  });
  it("sends the person to the Cloud page when this PC holds another account's data", () => {
    expect(restoredNotice("choose")).toMatch(/Account Management/);
  });
  it("says nothing when there was nothing to do", () => {
    for (const r of ["nothing", "kept", "later"] as const) expect(restoredNotice(r)).toBeNull();
  });
});
