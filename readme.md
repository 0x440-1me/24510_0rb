# dc_cmd_script

🛠️  Welcome to the lab.

`dc_cmd_script.js` is a Discord quest recon / automation payload. It crawls the Discord client for hidden webpack exports, hooks into quest state, and attempts to drive accepted quests from the inside.

> **For educational research only.** 

## what it does

This script is the kind of thing you drop into the console when you want to see what Discord is hiding behind the scenes.

- hunts internal Discord modules using webpackChunk logic
- extracts quest state and user progress data
- identifies accepted active quests for the logged-in user
- applies spoofed progress strategies for supported quests
- automatically retries the quest runner after it stops, respecting Discord rate-limit delays
- exposes `window.stopQuestRunner()` to stop the active runner
- exposes `window.stopQuestProgram()` to stop the full recurring program

## supported quest payloads

- `WATCH_VIDEO` / `WATCH_VIDEO_ON_MOBILE`
  - forges video progress updates directly through Discord's quest API.
- `PLAY_ON_DESKTOP`
  - simulates a desktop app session by spoofing running game metadata.
- `STREAM_ON_DESKTOP`
  - fakes stream metadata so Discord thinks you're streaming.
- `PLAY_ACTIVITY`
  - pumps heartbeat updates to emulate activity.

## drop-in usage

1. open Discord.
2. open devtools / console in the Discord client.
3. paste the contents of `dc_cmd_script.js`.
4. watch it scan and process your accepted quests.

stop the active runner anytime:

```js
window.stopQuestRunner();
```
To stop the full recurring program:

```js
window.stopQuestProgram();
```

## why this exists

This repo is a study in Discord client internals and quest flow mechanics. It's about:

- doing recon on Discord's webpack-bundled runtime
- finding the hidden stores and dispatchers that power quest updates
- understanding how quest progress can be observed and manipulated

## notes from the field

- browser-only runs may not fully support desktop-level quest spoofing.
- some quests still need legit client state or real interaction.
- Discord updates can break the detection logic fast.
- use this responsibly — it's an experiment, not a cheat sheet.

## changelog

### 2026-11-14 (module drift fix)

- Current Discord builds no longer expose `GuildChannelStore.getSFWDefaultChannel`, so the old fingerprint threw `Could not find GuildChannelStore` and — because all seven modules were resolved up front — aborted every cycle before any quest ran.
- Module lookup is now two-stage: the historical `exports.<key>` fingerprints first, then a scored scan over every webpack export (and its direct properties) for the method names unique to that store/API object. A drifted module is still used and reported once as a warning.
- Resolution is lazy and per quest type: `WATCH_VIDEO` needs only the API client, desktop tasks need their store plus the dispatcher, `PLAY_ACTIVITY` needs the API client plus *either* `ChannelStore` or `GuildChannelStore`. A missing module now skips that one quest type instead of stopping the run.
- `PLAY_ACTIVITY` tries the private-channel path first and falls back to guild voice, so it no longer depends on the guild store existing.
- New handle `window.__questRunnerDiagnose()` prints how each module resolved (`via: fingerprint|scan`, export path, matched methods) so the next Discord update names the module that moved.

### 2026-11-14

- Refactor: split the payload into discover → enroll → run → cool-down sections with a per-task strategy table instead of a nested `if/else` chain.
- Every 429 path now goes through one `Retry-After` parser instead of three copies; `fetchQuests` keeps the shared in-flight request so concurrent callers do not double-fetch.
- `PLAY_ON_DESKTOP` / `STREAM_ON_DESKTOP` now wait for the quest to finish (or for a stop) and restore every patched store method in a `finally`. Previously they returned immediately, so the runner re-spoofed the same quest every 10s and left `RunningGameStore.getRunningGames` / `ApplicationStreamingStore.getStreamerActiveStreamMetadata` patched forever.
- Quests that cannot be driven (browser, no voice channel, unsupported task, stalled video) are added to the skip set, so the runner no longer re-picks them every 10 seconds.
- `WATCH_VIDEO` stops when the API reports `completed_at`, aborts on `window.stopQuestRunner()`, and gives up after 60s without accepted progress instead of looping forever.
- `window.__questRunnerRetryAfterMs` is now internal state; the public handles are still `window.stopQuestRunner()` / `window.stopQuestProgram()`.
- Removed the `delete window.$` side effect and the duplicated "loaded" log per cycle.

### 2026-09-26

- Added automatic enrollment for available quests before each runner cycle.
- Added recurring runner cycles with a 60-second minimum pause and Discord Retry-After handling.
- The program exits after no unaccepted available quests remain.
- Added `window.stopQuestProgram()` to stop the full loop; `window.stopQuestRunner()` stops the active runner.

## author

- `0x440_1me`

---

This is a research artifact. Keep it in the lab.

## windows desktop app - orb farm v2.0.0

A native Rust desktop app (`orb-farm/`, MIT) that runs this payload inside your own Discord client
over the local DevTools port and shows quest progress and orbs in one window. It embeds
`dc_cmd_script.js` verbatim and never reads, copies or stores your Discord token.

- source: [`orb-farm/`](orb-farm) - `cargo build --release`, `cargo test`
- download: Releases -> `v2.0.0 Windows x64` (`24510_0rb-v2.0.0-windows-x64.zip`, verify with `SHA256SUMS.txt`)
- requires Windows x64 and the Discord Electron client started with `--remote-debugging-port=9222`
  (the app's Setup page offers a guided relaunch).
