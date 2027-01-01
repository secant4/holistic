import { openUrl } from "@tauri-apps/plugin-opener";
import { Copy, ExternalLink } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { cx, Field, GlassButton, GlassModal, GlassToggle, Segmented } from "../../components/glass";
import { api } from "../../lib/ipc";
import { asText, diagnostics, issueLink, type Facts, type Report } from "../../lib/report";
import { useApp, usePick } from "../../lib/store";
import { useVersion } from "../../lib/version";
import { encoderFact } from "../capture/encoders";
import { badges } from "../deskctrl/battery";

/** Reads once when it opens. Windows is asked about mice and keyboards, the devices themselves are not. */
function useFacts(): Facts {
  const { settings, capture, tab } = usePick("settings", "capture", "tab");
  const version = useVersion();
  const [pc, setPc] = useState({ os: "Windows", arch: "" });
  const [found, setFound] = useState<Pick<Facts, "devices" | "badges">>({ devices: [], badges: [] });
  const [auto, setAuto] = useState("");
  useEffect(() => {
    if (settings!.modules.capture) void api.diagnostics().then((d) => setAuto(d.autoEncoder ?? ""), () => {});
    void api.system().then(setPc, () => {});
    if (settings!.modules.deskctrl) void api.desk.battery("windows").then(({ devices }) => setFound({ devices, badges: devices.map((d) => badges(d, false, false).map((b) => b.text).join(", ")) }), () => {});
  }, []);
  return { version, ...pc, ...found, view: `Settings, ${tab}`, appearance: settings!.appearance, eco: settings!.general.ecoMode, encoder: encoderFact(settings!.capture.encoder, capture?.encoder ?? "", auto) };
}

export function ReportIssue({ onClose }: { onClose: () => void }) {
  const [kind, setKind] = useState<Report["kind"]>("bug");
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const [include, setInclude] = useState(true);
  // Messages of the app would be behind the dialog.
  const [said, setSaid] = useState("");
  const first = useRef<HTMLInputElement>(null);
  useEffect(() => first.current?.focus(), []);
  const facts = useFacts();
  const about = useMemo(() => diagnostics(facts), [facts]);
  const report: Report = { kind, title, text, diagnostics: include ? about : "" };
  const open = async () => {
    const { url, whole } = issueLink(report);
    const copied = whole || (await navigator.clipboard.writeText(asText(report)).then(() => true, () => false));
    try {
      await openUrl(url);
    } catch {
      return setSaid("The browser could not be opened. Copy the text and go to github.com/secant4/holistic/issues.");
    }
    if (!whole) return setSaid(`Your text is too long for a link, so it is cut off in the form.${copied ? " All of it is on your clipboard: paste it over the short one." : ""}`);
    useApp.getState().toast("Opened in your browser. Nothing is sent until you submit it there.");
    onClose();
  };
  const copy = () => navigator.clipboard.writeText(asText({ ...report, diagnostics: about })).then(() => setSaid(text.trim() ? "Copied your text and the diagnostics." : "Copied the diagnostics."), () => setSaid("The clipboard is not available."));
  return (
    <GlassModal title="Report an Issue" onClose={onClose}>
      <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void open(); }}>
        <Segmented label="Type" value={kind} onChange={setKind} options={[{ value: "bug", label: "Bug Report" }, { value: "feature", label: "Feature Request" }]} />
        <Field label="Title"><input ref={first} className="field" required maxLength={120} value={title} onChange={(e) => setTitle(e.target.value)} placeholder={kind === "bug" ? "Clip hotkey does nothing" : "Rename clips in the list"} /></Field>
        <Field label={kind === "bug" ? "What happened?" : "What should Holistic do?"}><textarea className="field" rows={4} value={text} onChange={(e) => setText(e.target.value)} /></Field>
        <div>
          <GlassToggle label="Include safe system diagnostics" hint="Exactly the lines below. No names, folders or files." checked={include} onChange={setInclude} />
          {include && <pre aria-label="Diagnostics" className="mt-1 rounded-[10px] bg-(--well) p-3 font-mono text-[11px] leading-relaxed whitespace-pre-wrap text-dim select-text">{about}</pre>}
        </div>
        <p role="status" className={cx("text-accent", !said && "hidden")}>{said}</p>
        <p className="label">Opens a filled-in form in your browser, where you can read and change everything first. You need a GitHub account, and issues are public.</p>
        <div className="flex flex-wrap justify-end gap-2">
          <GlassButton icon={Copy} onClick={copy}>Copy Diagnostics</GlassButton>
          <GlassButton variant="primary" type="submit" icon={ExternalLink} disabled={!title.trim()}>Open on GitHub</GlassButton>
        </div>
      </form>
    </GlassModal>
  );
}
