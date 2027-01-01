import css from "../index.css?raw";
import { THEMES } from "./look";

/** Works out colors from the real stylesheet, so the tests cannot drift away from it. Only knows what index.css uses. */
export type Rgba = [number, number, number, number];

const clean = css.replace(/\/\*[\s\S]*?\*\//g, "");
const block = (head: string) => clean.split(`${head} {`)[1]?.split("}")[0] ?? "";
const read = (text: string) => Object.fromEntries([...text.matchAll(/(--[\w-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!.trim()]));

/** Splits at the top level only. */
function split(text: string, at: string) {
  const out = [""];
  let depth = 0;
  for (const c of text) {
    if (c === "(") depth++;
    if (c === ")") depth--;
    if (c === at && !depth) out.push("");
    else out[out.length - 1] += c;
  }
  return out.map((s) => s.trim()).filter(Boolean);
}
const inside = (text: string) => text.slice(text.indexOf("(") + 1, text.lastIndexOf(")"));
/** calc(), min(), max() and clamp() with plain numbers. */
function number(text: string): number {
  const js = text.replace(/calc\(/g, "(").replace(/clamp\(([^,]+),/g, "limit($1,").replace(/\b(min|max)\(/g, "Math.$1(").replace(/%/g, "");
  return Function("limit", `return ${js}`)((lo: number, v: number, hi: number) => Math.max(lo, Math.min(v, hi)));
}

export function theme(id: string, opacity: number, glass: "blur" | "solid" = "blur") {
  const light = THEMES.find((t) => t.id === id)?.light;
  const vars: Record<string, string> = {
    ...read(block("@theme")), ...read(block(":root")), ...(light ? read(block(':root[data-tone="light"]')) : {}), ...read(block(`:root[data-theme="${id}"]`)),
    ...(glass === "solid" ? read(block(':root[data-glass="solid"]')) : {}), "--glass-opacity": String(opacity),
  };
  const expand = (text: string): string => {
    const next = text.replace(/var\((--[\w-]+)\)/g, (_, name: string) => vars[name] ?? "");
    return next === text ? text : expand(next);
  };
  const parse = (text: string): Rgba => {
    if (text === "transparent") return [0, 0, 0, 0];
    if (text.startsWith("#")) {
      const hex = text.length === 4 ? [...text.slice(1)].map((c) => c + c).join("") : text.slice(1);
      return [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16)).concat(1) as Rgba;
    }
    if (text.startsWith("color-mix(in srgb")) {
      const [, first, second] = split(inside(text), ",") as [string, string, string];
      const [color, ...share] = split(first, " ");
      const [a, b, t] = [parse(color!), parse(second), number(share.join(" ")) / 100];
      return a.map((v, i) => v * t + b[i]! * (1 - t)) as Rgba;
    }
    const [color, alpha = "1"] = split(inside(text), "/");
    return [...split(color!, " ").map(Number), Math.min(1, number(alpha))] as Rgba;
  };
  return {
    color: (name: string) => parse(expand(`var(${name})`)),
    /** The layers of a background from the top one down, at its upper or lower end. */
    layers: (name: string, end: "top" | "bottom") =>
      split(expand(`var(${name})`), ",").map((l) => {
        if (!l.startsWith("linear-gradient")) return parse(l);
        const stops = split(inside(l), ",").filter((s) => !/^\d+deg$/.test(s));
        return parse(end === "top" ? stops[0]! : stops.at(-1)!);
      }),
  };
}

export const over = (top: Rgba, back: Rgba): Rgba => [0, 1, 2].map((i) => top[i]! * top[3] + back[i]! * (1 - top[3])).concat(1) as Rgba;
/** Paints layers, listed from the top one down, onto an opaque color. */
export const paint = (layers: Rgba[], back: Rgba) => layers.reduceRight((b, l) => over(l, b), back);

function luminance([r, g, b]: Rgba) {
  const f = (v: number) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4);
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
}
export function ratio(a: Rgba, b: Rgba) {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}
