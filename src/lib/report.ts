import type { Battery, Settings } from "./ipc";

const NEW_ISSUE = "https://github.com/secant4/holistic/issues/new";
/** Windows hands links of up to 2083 characters to the browser for certain. GitHub takes more. */
export const LINK_LIMIT = 2000;

export interface Facts {
  version: string; os: string; arch: string; view: string;
  appearance: Pick<Settings["appearance"], "layout" | "railPlacement" | "dockPlacement">;
  eco: boolean; encoder: string;
  devices: Pick<Battery, "kind" | "model">[];
  /** What DeskCtrl shows for a device, in the order of `devices`. */
  badges: string[];
}

/** Everything a report says about the PC. Only what is listed here: no folders, file names, device names or people. */
export function diagnostics(f: Facts): string {
  const { layout, railPlacement, dockPlacement } = f.appearance;
  const place = layout === "rail" ? `, ${railPlacement}` : layout === "dock" ? `, ${dockPlacement}` : "";
  return [
    `Holistic ${f.version}`,
    `${f.os}, ${f.arch}`,
    `View: ${f.view}`,
    `Layout: ${layout}${place}`,
    `Eco Mode: ${f.eco ? "on" : "off"}`,
    `Encoder: ${f.encoder || "none"}`,
    ...f.devices.map((d, i) => `${d.kind === "mouse" ? "Mouse" : "Keyboard"} ${d.model || "without USB id"}: ${f.badges[i]}`),
  ].join("\n");
}

export interface Report { kind: "bug" | "feature" | "crash"; title: string; text: string; /** Empty = left out. */ diagnostics: string }

/** For the clipboard. */
export const asText = (r: Report) => [r.text.trim(), r.diagnostics && `Diagnostics:\n${r.diagnostics}`].filter(Boolean).join("\n\n");

/** The fields are named like in `.github/ISSUE_TEMPLATE`. Labels are set there: in a link they lead everyone but the owner to an error page. */
function link(r: Report, text: string): string {
  const fields = r.kind !== "feature"
    ? { template: r.kind === "bug" ? "bug_report.yml" : "crash_report.yml", title: r.title.trim(), "what-happened": text, diagnostics: r.diagnostics }
    : { template: "feature_request.yml", title: r.title.trim(), summary: text, details: r.diagnostics && `Diagnostics:\n${r.diagnostics}` };
  return `${NEW_ISSUE}?${new URLSearchParams(Object.entries(fields).filter(([, v]) => v))}`;
}

/** A link to a filled-in form on GitHub. A text that is too long for it is shortened. */
export function issueLink(r: Report): { url: string; whole: boolean } {
  const text = r.text.trim();
  const url = link(r, text);
  if (url.length <= LINK_LIMIT) return { url, whole: true };
  const letters = [...text]; // whole characters, so none is cut in two
  let [fits, tooLong] = [0, letters.length];
  while (tooLong - fits > 1) {
    const middle = (fits + tooLong) >> 1;
    if (link(r, `${letters.slice(0, middle).join("")}…`).length <= LINK_LIMIT) fits = middle;
    else tooLong = middle;
  }
  return { url: link(r, `${letters.slice(0, fits).join("")}…`), whole: false };
}
