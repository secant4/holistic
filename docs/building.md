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

## Publish a new version

Copies of Holistic only install updates that are signed with Holistic's own key. It is made once, and the file must never get into the
repository:

```
npm run tauri signer generate -- -w ~/.tauri/holistic.key
```

The public half is `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`. Keep a copy of the private file somewhere safe: without it,
nobody who has Holistic can be offered an update again. `npm run app:build` finds the key in that place. `npm run tauri build` and a build
server need it in `TAURI_SIGNING_PRIVATE_KEY`, and its password, if it has one, in `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. On GitHub both belong
under **Settings > Secrets and variables > Actions**. In a fork without the key, `npm run app:build` makes an installer without an update.

1. Set the new version in `package.json` and `src-tauri/Cargo.toml`. A test fails if they differ.
2. Run the tests, then `npm run app:build`.
3. Write what is new into a text file. Holistic shows it as plain text, so no Markdown.
4. `npm run app:latest -- notes.txt` checks the signature and writes `latest.json` and `SHA256SUMS.txt` next to the installer.
5. Commit, push, and publish the release with all three files:

```
cd src-tauri/target/release/bundle/nsis
gh release create v0.2.0 Holistic_0.2.0_x64-setup.exe latest.json SHA256SUMS.txt --repo secant4/holistic --title "Holistic 0.2.0" --notes-file notes.txt
```

Holistic reads `latest.json` from the release that GitHub marks as the latest. A draft or pre-release is not offered to anyone.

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
| `src/lib/updates.ts`, `src-tauri/src/update.rs` | Updates |
| `.github/ISSUE_TEMPLATE`, `src/lib/report.ts` | Problem reports; the field names have to match |
| `src-tauri/src/crash`, `src/lib/crash.ts` | What crashed and why; the second has the wording and the report |
| `src-tauri/src/eco.rs` | What may run in the background, and what Eco Mode limits |
| [stack-decisions.md](stack-decisions.md) | Choices, native dependencies, known limits |
| [defender-safety.md](defender-safety.md) | What Holistic does and does not do on a PC |
