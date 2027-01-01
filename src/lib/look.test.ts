import { describe, expect, it } from "vitest";
import { over, paint, ratio, theme, type Rgba } from "./css.testing";
import { ACCENTS, accentFor, clampGlass, contrast, GLASS, navOf, THEMES, TRANSLUCENT } from "./look";

const STATUS = ["--color-accent", "--color-good", "--color-warn", "--color-bad"];
const grey = (v: number): Rgba => [v, v, v, 1];
const hex = (c: Rgba) => `#${c.slice(0, 3).map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}`;

describe("Themes", () => {
  it.each(THEMES)("$name is readable on every opaque surface", ({ id, back, accent }) => {
    // At the lowest opacity: opaque surfaces must not notice it.
    const { color } = theme(id, GLASS.min, "solid");
    expect(hex(color("--canvas"))).toBe(back);
    expect(hex(color("--color-accent"))).toBe(accent);
    for (const surface of ["--canvas", "--glass-1", "--glass-3", "--glass-3-over"]) {
      const on = (text: string) => ratio(color(text), color(surface));
      expect(on("--color-ink"), `ink on ${surface}`).toBeGreaterThan(10);
      expect(on("--color-dim"), `dim on ${surface}`).toBeGreaterThan(4.5);
      expect(on("--color-accent"), `accent on ${surface}`).toBeGreaterThan(4.5);
      for (const c of ["--color-faint", "--color-good", "--color-warn", "--color-bad"]) expect(on(c), `${c} on ${surface}`).toBeGreaterThan(3);
    }
    expect(ratio(color("--color-on-accent"), color("--color-accent"))).toBeGreaterThan(4.5);
  });

  it("keeps every accent readable on every theme", () => {
    for (const { id, back } of THEMES) {
      for (const { hex } of [...ACCENTS, { hex: "#000000" }, { hex: "#ffffff" }, { hex: "#1133ee" }]) {
        const { accent, onAccent } = accentFor(hex, id);
        expect(contrast(accent, back), `${hex} on ${id}`).toBeGreaterThanOrEqual(4.5);
        expect(contrast(onAccent, accent), `text on ${hex}`).toBeGreaterThanOrEqual(4.5);
      }
    }
    expect(accentFor("#7cc0ff", "liquid").accent).toBe("#7cc0ff");
  });
});

describe("Layouts", () => {
  it("know where the navigation is", () => {
    const at = (layout: "rail" | "dock" | "focus") => navOf({ layout, railPlacement: "right", dockPlacement: "top" });
    expect([at("rail"), at("dock"), at("focus")]).toEqual(["right", "dock-top", "none"]);
  });
});

describe("Liquid Glass opacity", () => {
  // What can be behind the page, measured on Windows 11. Acrylic in front is 146 over white, 54 over black and
  // 152 152 0 over yellow; a window in the background turns 84. Mica is 32 and 243; the second value is a margin.
  const ACRYLIC: Rgba[] = [grey(146), [152, 152, 0, 1], grey(54), grey(84)];
  const MICA_LIGHT = [grey(243), grey(211)];
  const BEHIND: Record<string, Rgba[]> = { liquid: ACRYLIC, aurora: ACRYLIC, slate: [grey(32), grey(84)], daylight: MICA_LIGHT, parchment: MICA_LIGHT };
  const STEPS = Array.from({ length: 15 }, (_, i) => GLASS.min + i * 0.05);

  /** Every surface text stands on, over the worst that can be behind it. */
  function surfaces(id: string, opacity: number) {
    const { color, layers } = theme(id, opacity);
    // A white or black picture in the page: full strength behind a message, dimmed by half behind a dialog.
    const [picture, dimmed] = THEMES.find((t) => t.id === id)!.light ? [grey(0), grey(0)] : [grey(255), grey(128)];
    const plain: [string, Rgba][] = [];
    const controls: [string, Rgba][] = [];
    for (const back of BEHIND[id]!) {
      const canvas = over(color("--canvas"), back);
      plain.push(["canvas", canvas], ["canvas under the left light", over(color("--glow"), canvas)], ["canvas under the right light", over(color("--glow-2"), canvas)]);
      for (const end of ["top", "bottom"] as const) {
        const panel = paint(layers("--glass-1", end), canvas);
        plain.push([`panel ${end}`, panel], [`drawer ${end}`, paint(layers("--glass-3", end), canvas)]);
        plain.push([`dialog ${end}`, paint(layers("--glass-3", end), dimmed)], [`message ${end}`, paint(layers("--glass-3-over", end), picture)]);
        controls.push([`control ${end}`, over(color("--glass-2"), panel)]);
      }
    }
    return { color, plain, controls };
  }

  it("is offered by exactly the themes that let the desktop through", () => {
    expect(TRANSLUCENT).toEqual(Object.keys(BEHIND));
  });
  it.each(STEPS)("keeps text and borders visible at %f", (opacity) => {
    for (const id of TRANSLUCENT) {
      const { color, plain, controls } = surfaces(id, opacity);
      for (const [where, surface] of [...plain, ...controls]) {
        const at = `${id}, ${where}`;
        const on = (text: string) => ratio(color(text), surface);
        const control = where.startsWith("control");
        expect(on("--color-ink"), `ink, ${at}`).toBeGreaterThan(4.5);
        expect(on("--color-dim"), `dim, ${at}`).toBeGreaterThan(control ? 3.9 : 4.5);
        if (!control) expect(on("--color-faint"), `faint, ${at}`).toBeGreaterThan(3);
        for (const c of STATUS) expect(on(c), `${c}, ${at}`).toBeGreaterThan(3.3);
        expect(ratio(over(color("--hairline"), surface), surface), `border, ${at}`).toBeGreaterThan(1.25);
      }
      expect(ratio(color("--color-on-accent"), color("--color-accent")), id).toBeGreaterThan(4.5);
    }
  });
  it("keeps the order of text strengths, and lets more through the lower it is", () => {
    for (const id of TRANSLUCENT) {
      const { color, plain } = surfaces(id, GLASS.min);
      const [ink, dim, faint] = ["--color-ink", "--color-dim", "--color-faint"].map((c) => ratio(color(c), plain[0]![1]));
      expect(ink! > dim! * 1.1 && dim! > faint! * 1.1, id).toBe(true);
      const alphas = STEPS.map((s) => theme(id, s).color("--canvas")[3]);
      expect(alphas.every((a, i) => !i || a > alphas[i - 1]!), `${id}: ${alphas}`).toBe(true);
    }
  });
  it("gives High Contrast what its name says", () => {
    const { color } = theme("contrast", GLASS.base, "solid");
    for (const surface of ["--canvas", "--glass-1", "--glass-2", "--glass-3"]) {
      for (const c of ["--color-ink", "--color-dim", "--color-faint", ...STATUS]) expect(ratio(color(c), color(surface)), `${c} on ${surface}`).toBeGreaterThan(7);
      expect(ratio(over(color("--hairline"), color(surface)), color(surface)), `border on ${surface}`).toBeGreaterThan(4.5);
    }
  });
  it("never leaves its range", () => {
    expect([0, 0.25, 0.333, 0.95, 7, NaN].map(clampGlass)).toEqual([0.25, 0.25, 0.33, 0.95, 0.95, GLASS.base]);
  });
});
