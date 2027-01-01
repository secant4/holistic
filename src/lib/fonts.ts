const files = import.meta.glob<string>("../assets/fonts/Vonica*.{woff2,ttf,otf}", { eager: true, query: "?url", import: "default" });

/** `Vonica-SemiBold.woff2` is weight 600. A plain or variable file covers every weight. */
function weight(path: string): string {
  const names: [RegExp, string][] = [[/thin/i, "100"], [/(extra|ultra)light/i, "200"], [/light/i, "300"], [/medium/i, "500"], [/(semi|demi)bold/i, "600"], [/(extra|ultra)bold/i, "800"], [/bold/i, "700"], [/black|heavy/i, "900"], [/regular|book/i, "400"]];
  return names.find(([r]) => r.test(path))?.[1] ?? "100 900";
}

/** Registers a local Vonica if there is one. The font stacks in index.css name it first. */
export function registerFonts() {
  for (const [path, url] of Object.entries(files)) {
    document.fonts.add(new FontFace("Vonica", `url("${url}")`, { weight: weight(path), style: /italic|oblique/i.test(path) ? "italic" : "normal", display: "swap" }));
  }
}
