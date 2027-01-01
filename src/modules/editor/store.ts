import { create } from "zustand";
import { api } from "../../lib/ipc";
import { attempt, beforeClose, useApp } from "../../lib/store";
import { clipsForSource, historyReducer, newHistory, type Edit, type History, type HistoryAction } from "./timeline";

interface EditorStore {
  projectId: string;
  name: string;
  history: History;
  selected: string | null;
  opened: boolean;
  dispatch(a: HistoryAction): void;
  edit(e: Edit): void;
}

/** Lives outside the view, so switching modules never loses work or undo history. */
export const useEditor = create<EditorStore>((set) => ({
  projectId: crypto.randomUUID(),
  name: "Untitled",
  history: newHistory(),
  selected: null,
  opened: false,
  dispatch: (a) => set((s) => ({ history: historyReducer(s.history, a) })),
  edit: (edit) => set((s) => ({ history: historyReducer(s.history, { type: "edit", edit }) })),
}));

/** Playhead kept apart: it changes every frame and only two small components follow it. */
export const usePlay = create<{ ms: number; playing: boolean }>(() => ({ ms: 0, playing: false }));
export const seek = (ms: number) => usePlay.setState({ ms: Math.max(0, Math.round(ms)) });

let timer: ReturnType<typeof setTimeout> | undefined;
let saving: Promise<unknown> = Promise.resolve();
export function saveNow() {
  clearTimeout(timer);
  timer = undefined;
  const { projectId, name, history } = useEditor.getState();
  saving = attempt(api.editor.save(projectId, name, history.present));
  return saving;
}
useEditor.subscribe((s, old) => {
  const sameProject = s.projectId === old.projectId;
  if (!sameProject || (s.history.present === old.history.present && s.name === old.name)) return;
  clearTimeout(timer);
  timer = setTimeout(saveNow, 800);
});

/** Write pending changes before replacing the project or losing the window. */
const flush = () => (timer ? saveNow() : saving);
beforeClose.add(flush);

export async function newProject() {
  await flush();
  seek(0);
  useEditor.setState({ projectId: crypto.randomUUID(), name: "Untitled", history: newHistory(), selected: null });
}

export async function openProject(id: string, name: string) {
  await flush();
  const timeline = await attempt(api.editor.load(id));
  if (!timeline) return;
  seek(0);
  useEditor.setState({ projectId: id, name, history: newHistory(timeline), selected: null });
}

export async function addMedia(path: string) {
  const media = await attempt(api.editor.import(path));
  if (!media) return;
  const { history, edit } = useEditor.getState();
  const known = history.present.sources.find((s) => s.path === media.path);
  const source = known ?? {
    id: crypto.randomUUID(), path: media.path, durationMs: media.durationMs, audioStreams: media.audioStreams, proxyPath: media.proxyPath,
  };
  const clips = clipsForSource(history.present, source, () => crypto.randomUUID(), media.width > 0);
  edit({ type: "insert", source, clips });
  useEditor.setState({ selected: clips[0]!.id });
  seek(clips[0]!.timelineStartMs);
  useApp.getState().toast(`Added to ${clips[0]!.trackId}`);
}
