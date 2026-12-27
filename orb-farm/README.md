# ORB FARM

A native Rust desktop app (egui / wgpu) that runs the
[0x440-1me/24510_0rb](https://github.com/0x440-1me/24510_0rb) Discord quest
payload inside your own Discord client and shows you what it is doing, so quest
rewards (orbs) can be farmed from one window.

The upstream `dc_cmd_script.js` is embedded verbatim (`assets/dc_cmd_script.js`)
and evaluated inside the Discord renderer over the Chrome DevTools Protocol. The
Rust side never rewrites it, never reads your Discord token, and never talks to
Discord's servers itself.

## What it does

- **Farm** page: link status, Start / Stop / Stop all / Diagnose, orbs banked
  (known rewards of completed quests, counted once per quest and persisted to
  `%LOCALAPPDATA%\orb-farm\state.json`), ready-to-claim count, live runner
  activity, and the quest ribbon: every quest with task type, progress bar,
  reward, and state (ACTIVE / READY TO CLAIM / DONE / AVAILABLE / UNSUPPORTED /
  EXPIRED). Click a quest for details and a Claim button.
- **Quests** page: the same cards with filters and search.
- **Console** page: everything the payload logs (`[0x440]`, `[AUTO-QUEST-ACCEPT]`)
  plus ORB FARM's own lines.
- **Setup** page: Discord process / executable / farm port / page target, and a
  one-click "Relaunch with farm port" (asks first) that closes Discord and
  starts it again with `--remote-debugging-port=9222`.
- **Payload** page: upstream provenance, the three public handles
  (`stopQuestRunner`, `stopQuestProgram`, `__questRunnerDiagnose`), the
  supported task payloads, and upstream field notes.

## Build and run

Windows x64, Rust 1.100+ (edition 2024). The release binary is built with the
GNU Rust toolchain (`stable-x86_64-pc-windows-gnu`) plus rust-lld and w64devkit
(linking the static winpthread archive through `RIBBON_PREVIEW_WINPTHREAD`);
see `build.rs` for the expected environment variables.

```bash
cargo build --release
cargo test
target/release/orb-farm.exe             # live window
target/release/orb-farm.exe --demo      # fixture data, no Discord contact
target/release/orb-farm.exe --capture out   # offscreen PNGs of every page
target/release/orb-farm.exe --check     # one-shot environment report
```

Runtime flags: `--port <n>` or `ORB_FARM_PORT` (default 9222).

## How the connection works

1. ORB FARM looks for the **Electron** Discord client
   (`%LOCALAPPDATA%\Discord\app-<version>\Discord.exe`, then PTB / Canary).
   The newer native "phoenix" client (`phoenix-<version>\Discord.exe`) has no
   DevTools surface, so it is only used as a fallback executable path.
2. It polls `http://127.0.0.1:9222/json/list` for a `page` target whose URL is
   `discord.com/...`. Discord only exposes that endpoint when it was started
   with `--remote-debugging-port=9222`, so Setup offers "Relaunch with farm
   port" (asks first, then `taskkill /F` + relaunch of the Electron exe).
3. It opens the target's websocket, enables `Runtime` and `Page`, reads
   `Page.getFrameTree` and pins every evaluation to the **default world of the
   main frame**. Discord's page also carries a hidden `about:blank` default
   context; evaluating without the pin sometimes lands there and sees no
   `webpackChunkdiscord_app`.
4. It injects `assets/probe.js` (`window.__orbFarmProbe()`, versioned via
   `PROBE_VERSION` in `payload.rs` so an updated helper always replaces an old
   one), which resolves Discord's REST client the same way the payload does
   (fingerprint, then scored scan) and reads `GET /quests/@me` every 4 seconds.
   HTTP 429 (response or rejected error object) honours `retry_after`.
5. Start evaluates the payload wrapped in a guard (`window.__orbFarmRunning`),
   so a second Start cannot double-run it. Stop calls `window.stopQuestRunner()`
   or `window.stopQuestProgram()`. Diagnose calls `window.__questRunnerDiagnose()`.
6. Console output is read from `Runtime.consoleAPICalled` events, so the UI
   shows exactly what the payload prints in DevTools. Lines starting with `✓`
   are shown without the tick (the monospace fallback lacks that glyph).

Verified live against the Discord Electron client 1.0.9275 (Electron 44 /
Chrome 152): the probe lists active quests (`via=fingerprint`), rewards come
from `config.rewards_config.rewards[].orb_quantity` (200 orbs for video quests,
700 for desktop quests), and the upstream payload enrolled and completed
supported quests end to end.

## Layout

```
assets/dc_cmd_script.js   upstream payload, verbatim
assets/probe.js           status probe + claim helper injected over CDP
src/payload.rs            embedded JS, log parsing, quest model, expressions
src/cdp.rs                CDP controller (websocket, evaluate, events)
src/discord.rs            Discord discovery, kill, launch with farm port
src/ledger.rs             persisted orbs ledger (count once per quest)
src/ui.rs                 dashboard
src/capture.rs            offscreen PNG capture for visual QA
src/art.rs, brand.rs      hero orb artwork, window/app mark
examples/live_probe.rs    dev helper: probe/diagnose a running Discord from CLI
tests/cdp_fixture.rs      end-to-end: headless Edge + mock Discord page
tests/fixtures/           the mock page (webpack registry + quest API stub)
tools/gnu-pthread/        static winpthread archive for the GNU toolchain
build-env.sh              exports the GNU toolchain env used on this machine
```

## Tests

- Unit tests: log parsing, ISO-8601 expiry parsing, quest status rules, summary
  maths, ledger persistence, diagnose rendering, UI state transitions.
- `tests/cdp_fixture.rs`: launches headless Edge on `discord_mock.html`, lets
  the real controller connect, probes, starts the real upstream payload, and
  waits for it to enroll and complete the mock video quest (it posts
  `video-progress` timestamps that the mock accepts). Skipped when no
  Edge/Chrome is installed.

## Honest limits

- Claiming is best-effort. The app posts to Discord's own claim endpoint
  `POST /quests/{id}/claim-reward` with `{platform: 0, location: 11,
  metadata_sealed: null, traffic_metadata_sealed: <quest's sealed blob>}`.
  In live testing Discord answered `403 Unknown Message (10008)` even through
  the client's own claim action, so ORB FARM surfaces the refusal and you claim
  those quests from Discord's Quests panel (the Farm page lists exactly which
  ones and how many orbs are waiting).
- Reward amounts come from `config.rewards_config.rewards[].orb_quantity`
  (`premium_orb_quantity` is ignored). Older quests without that field have no
  orb amount and bank 0.
- `PLAY_ON_DESKTOP` / `STREAM_ON_DESKTOP` need the real Discord desktop client
  and are skipped if a module drifted; `STREAM_ON_DESKTOP` also wants someone
  else in the voice channel. Diagnose names moved modules.
- The debug port is a local, unauthenticated DevTools endpoint while Discord
  runs. ORB FARM binds to 127.0.0.1 only; close Discord (or restart it without
  the flag) when you are done.
- Closing ORB FARM does not stop a payload that is already running inside
  Discord: the payload's loop lives in the page. Press Stop / Stop all first,
  or call `window.stopQuestProgram()` in Discord's DevTools.
- Upstream is a research artifact ("for educational use only"); treating it as
  a farming tool is your call.

## Credits

- Payload: `0x440_1me` - `0x440-1me/24510_0rb` (`dc_cmd_script.js`).
- Fonts: Space Grotesk under SIL OFL (`assets/SpaceGrotesk-OFL.txt`).
- Licence: MIT for the ORB FARM application and supporting files; the upstream
  legacy material (`dc_cmd_script.js`) keeps its original terms and is excluded
  from the MIT grant.
- Unofficial project, unaffiliated with Discord. Use at your own risk.
