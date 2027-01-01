# Building Holistic

You need Node 22 or newer, Rust with the MSVC toolchain, and the Visual Studio 2022 Build Tools.

```
npm install
npm run app:dev      # development, with hot reload
npm run app:build    # release build and installer
```

The installer ends up in `src-tauri\target\release\bundle\nsis`. `npm run tauri build` works as well, but leaves the folder names of
your PC in the program.

To try a build without touching your real library, set `HOLISTIC_DATA_DIR` to an empty folder first.

## Tests

```
npm test
npm run typecheck
cd src-tauri
cargo test
cargo clippy --all-targets
```

## Where things are

| Path | Contents |
| --- | --- |
| `src/shell` | Window buttons, top bar, rail, dock, intro, guided tour |
| `src/modules/*` | One view per module, loaded when it is opened |
| `src/components/glass` | Shared controls; the glass surfaces are in `src/index.css` |
| `src/lib/ipc.ts` | Every command and event, typed |
| `src-tauri/src/modules/*` | The backend of each module |
| `src-tauri/src/eco.rs` | What may run in the background, and what Eco Mode limits |
| [stack-decisions.md](stack-decisions.md) | Choices, native dependencies, known limits |
| [defender-safety.md](defender-safety.md) | What Holistic does and does not do on a PC |
