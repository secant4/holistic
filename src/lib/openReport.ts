import { openUrl } from "@tauri-apps/plugin-opener";
import { asText, issueLink, type Report } from "./report";
import { useApp } from "./store";

/** Opens the filled-in form in the browser. Returns what the user has to know, or null if all went well. */
export async function openReport(report: Report): Promise<string | null> {
  const { url, whole } = issueLink(report);
  const copied = whole || (await navigator.clipboard.writeText(asText(report)).then(() => true, () => false));
  try {
    await openUrl(url);
  } catch {
    return "The browser could not be opened. Copy the text and go to github.com/secant4/holistic/issues.";
  }
  if (!whole) return `Your text is too long for a link, so it is cut off in the form.${copied ? " All of it is on your clipboard: paste it over the short one." : ""}`;
  useApp.getState().toast("Opened in your browser. Nothing is sent until you submit it there.");
  return null;
}
