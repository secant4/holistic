import { createRoot } from "react-dom/client";
import App from "./App";
import { registerFonts } from "./lib/fonts";
import type { Policy, Settings } from "./lib/ipc";
import { applyLook } from "./lib/look";
import "./index.css";

registerFonts();
// The backend hands over the look with the window, so the very first frame already has the right colors.
const first = (window as { __LOOK__?: { appearance: Settings["appearance"]; policy: Policy } }).__LOOK__;
if (first) applyLook(first.appearance, first.policy, matchMedia("(prefers-reduced-motion: reduce)").matches);
createRoot(document.getElementById("root")!).render(<App />);
