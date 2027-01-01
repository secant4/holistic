import { getVersion } from "@tauri-apps/api/app";
import { useEffect, useState } from "react";
import { version as packaged } from "../../package.json";

/** The version of the running program. Tauri takes it from package.json, which also stands in until the program has answered. */
export function useVersion(): string {
  const [version, setVersion] = useState(packaged);
  useEffect(() => void getVersion().then(setVersion, () => {}), []);
  return version;
}
