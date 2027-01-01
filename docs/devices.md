# Supported mice and keyboards

Holistic reads the battery of any device that tells Windows its level, mostly over Bluetooth, or that uses the USB standard's battery
report. Once you allow it in DeskCtrl, it can also ask the devices below directly. [Defender and anti-cheat safety](defender-safety.md)
describes how that works and what it leaves alone.

| Devices | Reads | Changes, after you confirm | Tried on a real one |
| --- | --- | --- | --- |
| Razer Viper V3 Pro | Battery, DPI, polling rate, sleep time | DPI, polling rate, sleep time | Reading on the wireless receiver. Not the changes, not the cable. |
| 30 other wireless Razer mice, such as the DeathAdder V3 Pro and Basilisk V3 Pro | Battery | – | No |
| Logitech mice with HID++ | Battery, DPI, polling rate, as far as the mouse offers them | DPI, polling rate | No |
| Ninjutso Sora V2, Sora V3 and Ten | Battery | – | No |
| VXE Dragonfly R1, Redragon M913 and M916, Attack Shark R11 Ultra | Battery | – | No |
| Wooting keyboards | Selected profile | Selected profile | No |
| AULA F75 HE | Nothing; **Probe HID** lists its parts | – | Yes: it offers no battery level |

"No" means that the code follows public protocol descriptions and passes tests against a simulated device. If you own one, an
[issue](../../../issues) saying what works helps a lot.

## Add a device

All models are in [`table.json`](../src-tauri/src/modules/deskctrl/engine/table.json), one per line:

```json
{"id":"1532:00C1","name":"Razer Viper V3 Pro","link":"Wireless USB receiver","adapter":"razer","can":{"battery":"read"}}
```

| Field | Meaning |
| --- | --- |
| `id` | USB vendor and product. **List USB devices** in DeskCtrl shows it. Cable and receiver usually have different ones. `046D:*` stands for all products of a vendor. |
| `name`, `link` | What the card shows. |
| `adapter` | The protocol: `razer`, `logitech`, `ninjutso`, `compx` or `wooting`. Leave it out for a device with only a note. |
| `can` | `battery`, `dpi`, `polling`, `sleep` and `profile`, each `read` or `write`. What is missing is never sent. |
| `variant`, `transaction` | Differences between models of one maker. Copy them from the most similar model. |
| `dpi` | Smallest and largest DPI, for Razer mice. |
| `tested` | What you tried completely on a real device, such as `["battery"]`. |
| `note` | One sentence for the card, for example why there is no level. |
| `probe` | Shows **Probe HID**. Only for the AULA F75 HE so far. |

Start with `"can":{"battery":"read"}`. Add `write` only if the protocol of exactly this model is known, never on a guess. Then run `cargo test` in
`src-tauri`; it checks the table. Please name your source in the pull request, and do not copy code from projects with another license.
