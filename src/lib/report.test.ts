import { describe, expect, it } from "vitest";
import bug from "../../.github/ISSUE_TEMPLATE/bug_report.yml?raw";
import feature from "../../.github/ISSUE_TEMPLATE/feature_request.yml?raw";
import { asText, diagnostics, issueLink, LINK_LIMIT, type Facts, type Report } from "./report";

const facts: Facts = {
  version: "0.2.0", os: "Windows 11", arch: "x86_64", view: "Settings, General", eco: false, encoder: "h264_amf",
  appearance: { layout: "dock", railPlacement: "left", dockPlacement: "top" },
  devices: [{ kind: "mouse", model: "1532:00C1" }, { kind: "keyboard", model: "" }], badges: ["Direct HID (No OEM App), Partial", "Windows/BLE"],
};
const report = (p: Partial<Report> = {}): Report => ({ kind: "bug", title: "Hotkey does nothing", text: "I pressed it & nothing came.", diagnostics: diagnostics(facts), ...p });
const params = (r: Report) => Object.fromEntries(new URL(issueLink(r).url).searchParams);

describe("diagnostics", () => {
  it("say what is listed and nothing else", () => {
    expect(diagnostics(facts)).toBe("Holistic 0.2.0\nWindows 11, x86_64\nView: Settings, General\nLayout: dock, top\nEco Mode: off\nEncoder: h264_amf\nMouse 1532:00C1: Direct HID (No OEM App), Partial\nKeyboard without USB id: Windows/BLE");
  });
  it("leave out everything else that is in the objects they come from", () => {
    const full = { ...facts, paths: { clips: "C:\\Users\\someone\\Videos" }, devices: [{ kind: "mouse" as const, model: "1532:00C1", name: "Someone's mouse" }] };
    expect(diagnostics(full)).not.toMatch(/someone|\\/i);
  });
  it("name the side only where there is one", () => {
    const at = (layout: "rail" | "focus") => diagnostics({ ...facts, appearance: { ...facts.appearance, layout } }).split("\n")[3];
    expect([at("rail"), at("focus")]).toEqual(["Layout: rail, left", "Layout: focus"]);
  });
});

describe("the link to GitHub", () => {
  it("fills in fields that the forms have", () => {
    const b = params(report()), f = params(report({ kind: "feature" }));
    expect(b).toMatchObject({ template: "bug_report.yml", title: "Hotkey does nothing", "what-happened": "I pressed it & nothing came." });
    expect(f).toMatchObject({ template: "feature_request.yml", summary: "I pressed it & nothing came." });
    for (const [form, p] of [[bug, b], [feature, f]] as const)
      for (const id of Object.keys(p).filter((k) => !["template", "title"].includes(k))) expect(form).toContain(`id: ${id}\n`);
  });
  it("has no labels, which would lead others to an error page", () => {
    expect(params(report())).not.toHaveProperty("labels");
    expect(bug).toContain('labels: ["bug"]');
  });
  it("leaves out what is empty or not wanted", () => {
    expect(Object.keys(params(report({ text: " ", diagnostics: "" })))).toEqual(["template", "title"]);
  });
  it("shortens a long text, but never the diagnostics, and breaks no character", () => {
    for (const text of ["word ".repeat(2000), "🎮".repeat(900), "ö".repeat(5000)]) {
      const r = report({ text }), { url, whole } = issueLink(r);
      expect(whole).toBe(false);
      expect(url.length).toBeLessThanOrEqual(LINK_LIMIT);
      expect(url.length).toBeGreaterThan(LINK_LIMIT - 30);
      const p = params(r);
      expect(p.diagnostics).toBe(r.diagnostics);
      expect(p["what-happened"]).toMatch(/…$/);
      expect(text.startsWith(p["what-happened"]!.slice(0, -1))).toBe(true);
      expect(asText(r)).toContain(text.trim());
    }
  });
  it("fits even with the longest title in a wide alphabet", () => {
    expect(issueLink(report({ title: "漢".repeat(120), text: "x".repeat(900) })).url.length).toBeLessThanOrEqual(LINK_LIMIT);
  });
});
