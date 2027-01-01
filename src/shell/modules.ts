import { Clapperboard, Gift, House, Keyboard, Library, Settings as Cog, Video, type LucideIcon } from "lucide-react";
import { lazy, type ComponentType } from "react";
import type { AppId, ModuleId, Settings, ViewId } from "../lib/ipc";

interface ModuleDef { title: string; icon: LucideIcon; searchable?: string; View: ComponentType; load: () => Promise<unknown> }

const view = (title: string, icon: LucideIcon, load: () => Promise<{ default: ComponentType }>, searchable?: string): ModuleDef => ({ title, icon, searchable, load, View: lazy(load) });

/** Each view is its own chunk, loaded on first use and unmounted when you leave it. */
export const VIEWS: Record<ViewId, ModuleDef> = {
  home: view("Home", House, () => import("../modules/home/View")),
  snapback: view("Snapback", Library, () => import("../modules/snapback/View"), "Search clips, games, tags, notes"),
  editor: view("Editor", Clapperboard, () => import("../modules/editor/View")),
  capture: view("Capture", Video, () => import("../modules/capture/View")),
  deskctrl: view("DeskCtrl", Keyboard, () => import("../modules/deskctrl/View")),
  froobies: view("Froobies", Gift, () => import("../modules/froobies/View"), "Search offers"),
  settings: view("Settings", Cog, () => import("../modules/settings/View"), "Search settings"),
};
const ORDER: AppId[] = ["snapback", "editor", "capture", "deskctrl", "froobies", "settings"];

/** Everything that is switched on, in navigation order. Settings always is. */
export const available = (modules: Settings["modules"]): AppId[] => ORDER.filter((id) => id === "settings" || modules[id as ModuleId]);
