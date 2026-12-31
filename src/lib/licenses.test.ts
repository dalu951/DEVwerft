import { describe, expect, it } from "vitest";
import { i18n } from "./i18n/index.svelte";
import { licenseHint, licenseSummary, licenseText, type Licenses, type PackageLicense } from "./licenses";

const entry = (part: Partial<PackageLicense> = {}): PackageLicense => ({
  ecosystem: "npm",
  name: "a",
  version: "1.0.0",
  license: null,
  group: "unclear",
  installed: true,
  ...part,
});
const found = (part: Partial<Licenses> = {}): Licenses => ({ fine: 3, duties: [], unclear: [], unchecked: [], ...part });

describe("Lizenzen", () => {
  it("nennt nur vollständig Geklärtes unproblematisch", () => {
    i18n.set("de");
    const fine = licenseSummary(found());
    expect(fine).toContain("unproblematisch");
    for (const open of [
      found({ unclear: [entry()] }),
      found({ duties: [entry()] }),
      found({ unchecked: [{ file: "package.json", reason: "no-lockfile", count: 0 }] }),
      found({ fine: 0 }),
    ]) {
      expect(licenseSummary(open)).not.toBe(fine);
    }
  });

  it("sagt, warum eine Angabe fehlt", () => {
    expect(licenseText(entry({ license: "MPL-2.0" }))).toBe("MPL-2.0");
    expect(licenseText(entry())).not.toBe(licenseText(entry({ installed: false })));
  });

  it("schweigt vor dem Veröffentlichen, wenn nichts auffällt", () => {
    expect(licenseHint(found())).toBeNull();
    expect(licenseHint(found({ duties: [entry()], unclear: [entry(), entry()] }))).toMatch(/1 .*2 /);
  });
});
