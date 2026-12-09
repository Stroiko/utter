// Scripted end-to-end check for Shortcuts: drives the real built Utter like a user would.
//
//   node scripts/e2e/shortcuts.mjs
//
// It records a new push-to-talk shortcut in Settings, dictates with it, uses hands-free and
// Paste last transcript, and puts the shortcut back. It takes over the keyboard and focus for
// about a minute and overwrites the clipboard: read scripts/e2e/README.md first.
//
// Options: --shots <folder> (save pictures of the dialog), --port <n> (WebView2 remote-debugging port, default 9334), --exe <path> (the built
// utter.exe, default src-tauri/target/debug/utter.exe).

import { execFile, execFileSync, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { chromium } from "playwright-core";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..", "..");
const BUILD_COMMAND = "pnpm tauri build --debug --no-bundle";
const MAKE_AUDIO = path.join(HERE, "make-audio.ps1");
const HOLD_HOTKEY = path.join(HERE, "hold-hotkey.ps1");
const TARGETS = path.join(HERE, "targets.html");

/** The app loads the speech model before it says "ready in". */
const READY_TIMEOUT_MS = 180_000;
const PASTE_TIMEOUT_MS = 20_000;
const HOLD_MS = 900;
/** How long nothing must happen for "this did nothing" checks. */
const QUIET_MS = 3_000;

/** A formatted snippet (bold "Kevin"), said by the `alone` clip of make-audio.ps1. */
const SNIPPET = {
  trigger: "my email signature",
  doc: {
    type: "doc",
    content: [
      {
        type: "paragraph",
        content: [
          { type: "text", text: "Best, " },
          { type: "text", text: "Kevin", marks: [{ type: "bold" }] },
        ],
      },
    ],
  },
};
/** The dialog's name for each shortcut. (Up here: `main` runs before the end of the file is evaluated.) */
const NAMES = { push_to_talk: "Push to talk", hands_free: "Hands-free", paste_last: "Paste last transcript" };
const BOLD_KEVIN = /<(strong|b)\b[^>]*>(?:<[^>]+>)*\s*Kevin\s*(?:<\/[^>]+>)*<\/(strong|b)>/i;

const { values: opts } = parseArgs({
  options: {
    port: { type: "string", default: "9334" },
    exe: { type: "string" },
    shots: { type: "string" },
    help: { type: "boolean", short: "h", default: false },
  },
});
const EXE = path.resolve(opts.exe ?? path.join(ROOT, "src-tauri", "target", "debug", "utter.exe"));

/** Ends the run early after a FAIL that is already recorded: no more key presses, straight to
 * shutdown. (Declared up here: `main` runs before the end of the file is evaluated.) */
class StopRun extends Error {}

/** Where `--shots` saves pictures of the dialog, and the ones saved so far. */
const SHOTS = opts.shots ? path.resolve(opts.shots) : null;
const shotsTaken = [];

const results = [];
/** The test instance this script started; the only process it ever stops. */
let app = null;
/** This run's temp folder (test profile, database, audio); deleted at the end, also on Ctrl+C. */
let tmpDir = null;

process.on("SIGINT", () => {
  console.log("\nInterrupted: stopping the test instance.");
  killAppSync();
  if (tmpDir) fs.rmSync(tmpDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
  process.exit(130);
});
process.on("exit", killAppSync);

if (opts.help) {
  console.log("Usage: node scripts/e2e/shortcuts.mjs [--port 9334] [--exe <path to utter.exe>] [--shots <folder for screenshots>]");
  process.exit(0);
}
process.exit(await main());

async function main() {
  const port = Number(opts.port);
  if (!Number.isInteger(port) || port < 1024 || port > 65535) return fatal(`--port must be a number from 1024 to 65535, not ${show(opts.port)}.`);
  console.log("Utter Shortcuts end-to-end check (keyboard and focus in use for about a minute: please don't touch anything)");

  if (!fs.existsSync(EXE)) return fatal(`${EXE} is missing. Build it first: ${BUILD_COMMAND}`);
  console.log(`App: ${EXE} (built ${fs.statSync(EXE).mtime.toLocaleString()})`);
  const others = runningUtters();
  if (others.length) {
    console.log(`\n!! Another Utter is running (utter.exe, PID ${others.join(", ")}). It ignores this script's key presses,`);
    console.log("!! but it still reacts to your real keys: please don't dictate until this run has finished.\n");
  }
  if (await cdpAnswers(port)) return fatal(`Something already answers on port ${port} (a browser or app with remote debugging on). Pick a free port with --port.`);

  const tmp = (tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "utter-e2e-")));
  const dirs = { audio: path.join(tmp, "audio"), data: path.join(tmp, "data"), webview: path.join(tmp, "webview2") };
  for (const d of Object.values(dirs)) fs.mkdirSync(d, { recursive: true });
  const currentWav = path.join(tmp, "current.wav");

  let cdp = null;
  let edgeBrowser = null;
  let pressed = false;
  try {
    section("Starting");
    const clips = await makeAudio(dirs.audio);
    app = startApp({ port, currentWav, dataDir: dirs.data, webviewDir: dirs.webview });
    console.log(`Started the test instance (PID ${app.pid}); waiting for the speech model to load.`);
    const ready = await waitForLine(app, /ready in (\d+) ms/, READY_TIMEOUT_MS);
    check("app started in test mode", app.lines.some((l) => l.includes("TEST MODE")), ready.trim().replace(/^.*?(ready in)/, "$1"));

    cdp = await connectCdp(port, 30_000);
    const page = await findMainPage(cdp, 30_000);
    await page.getByText("Settings", { exact: true }).first().click();
    await page.getByRole("button", { name: "Change" }).first().click();
    await page.locator(".shortcuts-dialog").waitFor({ timeout: 10_000 });
    check("shortcuts start as the defaults", show(await shortcutKeys(page)) === show({ push_to_talk: ["Ctrl", "Win"], hands_free: ["Ctrl", "Win", "Space"], paste_last: ["Alt", "Shift", "Z"] }), show(await shortcutKeys(page)));

    await shot(page, "1-defaults");

    edgeBrowser = await chromium.launch({ channel: "msedge", headless: false });
    const edge = await edgeBrowser.newPage({ viewport: null });
    await edge.goto(pathToFileURL(TARGETS).href);
    // Not "Utter …": the app's own windows are found by that title.
    const title = `Shortcut check ${randomUUID().slice(0, 8)}`;
    await edge.evaluate((t) => (document.title = t), title);
    const ctx = { page, edge, title, currentWav, clips };
    pressed = true;

    section("Default shortcuts");
    await dictate(ctx, "hold Ctrl+Win dictates", { keys: "Ctrl+Win", clip: "none", expect: (r) => r.value.includes("weather") });
    await handsFree(ctx);

    section("A new push-to-talk shortcut");
    await record(ctx, "push_to_talk", "Ctrl+Alt");
    const keys = await shortcutKeys(page);
    check("recorded Ctrl + Alt for push to talk", show(keys.push_to_talk) === show(["Ctrl", "Alt"]), show(keys.push_to_talk));
    await shot(page, "3-ctrl-alt-saved");
    check("the app saved it", app.lines.some((l) => /shortcuts: PushToTalk set to Ctrl\+Alt/.test(l)));
    await dictate(ctx, "hold Ctrl+Alt dictates", { keys: "Ctrl+Alt", clip: "none", expect: (r) => r.value.includes("weather") });
    await nothingHappens(ctx, "the old Ctrl+Win no longer dictates", "Ctrl+Win");

    section("Refused and cancelled recordings");
    await record(ctx, "paste_last", "Ctrl+Alt");
    const problem = await rowFor(page, "Paste last transcript").locator(".shortcut-problem").innerText().catch(() => "");
    check("a shortcut already in use is refused, with a reason", /Push to talk/.test(problem), show(problem));
    await shot(page, "4-refused");
    check("the refused shortcut is unchanged", show((await shortcutKeys(page)).paste_last) === show(["Alt", "Shift", "Z"]));
    await record(ctx, "hands_free", "Esc");
    const escProblem = await rowFor(page, "Hands-free").locator(".shortcut-problem").count();
    check(
      "Esc cancels a recording (no error shown) and keeps the dialog open",
      show((await shortcutKeys(page)).hands_free) === show(["Ctrl", "Win", "Space"]) && escProblem === 0 && (await page.locator(".shortcuts-dialog").isVisible()),
      escProblem ? "the dialog treated Esc as a shortcut and refused it" : "",
    );

    section("Paste last transcript");
    const last = await dictate(ctx, "dictate a sentence to paste again", { keys: "Ctrl+Alt", clip: "none", expect: (r) => r.value.includes("weather") });
    await dictate(ctx, "Alt+Shift+Z pastes it again, and types no Z", { keys: "Alt+Shift+Z", ms: 250, expect: (r) => r.value === last.value });
    await page.evaluate((s) => window.__TAURI_INTERNALS__.invoke("snippets_add", { trigger: s.trigger, doc: s.doc }), SNIPPET);
    await dictate(ctx, "a formatted snippet arrives bold", { keys: "Ctrl+Alt", clip: "alone", target: "#rich", expect: (r) => BOLD_KEVIN.test(r.html) });
    await dictate(ctx, "Alt+Shift+Z keeps the snippet's formatting", { keys: "Alt+Shift+Z", ms: 250, target: "#rich", expect: (r) => BOLD_KEVIN.test(r.html) });

    section("Reset");
    await rowFor(page, "Push to talk").locator(".shortcut-reset").click();
    await sleep(500);
    check("Reset puts push to talk back to Ctrl + Win", show((await shortcutKeys(page)).push_to_talk) === show(["Ctrl", "Win"]));
    await dictate(ctx, "hold Ctrl+Win dictates again", { keys: "Ctrl+Win", clip: "none", expect: (r) => r.value.includes("weather") });
  } catch (e) {
    if (e instanceof StopRun) console.log(`\nStopping early: ${e.message}`);
    else check("run finished", false, e.message);
  } finally {
    section("Shutting down");
    if (edgeBrowser) await edgeBrowser.close().catch(() => {});
    if (cdp) await cdp.close().catch(() => {});
    await stopApp();
    try {
      fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
      console.log(`Deleted ${tmp}`);
    } catch (e) {
      console.log(`Could not delete ${tmp}: ${e.message}`);
    }
  }

  const problems = app?.lines.filter((l) => /\b(WARN|ERROR)\b/.test(l) && !l.includes("TEST MODE")) ?? [];
  if (problems.length) {
    console.log("\nApp warnings and errors:");
    for (const l of problems) console.log(`  ${l}`);
  }
  if (shotsTaken.length) console.log(`\nScreenshots:\n${shotsTaken.map((p) => `  ${p}`).join("\n")}`);
  if (pressed) console.log("\nNOTE: this run overwrote the clipboard. Utter put back text it found there; anything else that was on it is gone.");
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed} passed, ${failed} failed.`);
  return failed ? 1 : 0;
}

// ---------------------------------------------------------------------------------------------
// The Shortcuts dialog

/** The saved shortcuts, by id, as the app reports them. */
async function shortcutKeys(page) {
  const list = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("shortcuts_get"));
  return Object.fromEntries(list.map((s) => [s.id, s.keys]));
}

function rowFor(page, name) {
  return page.locator(".shortcut-row").filter({ has: page.locator(".setting-name", { hasText: new RegExp(`^${name}$`) }) });
}

/** With `--shots`, saves a picture of Utter's window as it looks now. */
async function shot(page, name) {
  if (!SHOTS) return;
  fs.mkdirSync(SHOTS, { recursive: true });
  const file = path.join(SHOTS, `shortcuts-${name}.png`);
  await page.screenshot({ path: file });
  shotsTaken.push(file);
}

/** Clicks a shortcut in the dialog and presses `keys` with Utter's main window in front. */
async function record({ page }, id, keys) {
  const button = rowFor(page, NAMES[id]).locator(".shortcut-keys");
  await button.click();
  await page.locator(".shortcut-keys.is-recording").waitFor({ timeout: 5_000 });
  if (id === "push_to_talk") await shot(page, "2-recording");
  await holdKeys({ keys, ms: 250, title: "Utter", pid: app.pid, what: `recording ${keys} for ${NAMES[id]}` });
  await page.locator(".shortcut-keys.is-recording").waitFor({ state: "detached", timeout: 5_000 }).catch(() => {
    check(`recording ${keys} for ${NAMES[id]} finished`, false, "the dialog was still waiting for keys 5 s after they were let go");
    throw new StopRun("the dialog hides every key while it records, so no more keys are pressed.");
  });
}

// ---------------------------------------------------------------------------------------------
// Dictation into Edge

/** Empties both boxes and puts the cursor in `target`, with the Edge window in front. */
async function aim({ edge }, target) {
  await edge.evaluate(() => {
    document.querySelector("#plain").value = "";
    document.querySelector("#rich").innerHTML = "";
  });
  const box = edge.locator(target);
  await box.focus();
  await edge.bringToFront();
  await box.focus();
  await sleep(300);
}

/** Presses `keys` over the Edge page and checks what was pasted. `clip`: the audio to "say". */
async function dictate(ctx, name, { keys, ms = HOLD_MS, clip, target = "#plain", expect }) {
  await aim(ctx, target);
  const mark = app.lines.length;
  const got = await withClip(clip && ctx.clips[clip], ctx.currentWav, async () => {
    await holdKeys({ keys, ms, title: ctx.title, what: name });
    return waitForPaste(ctx.edge, target);
  });
  if (!got) {
    check(name, false, `nothing arrived within ${PASTE_TIMEOUT_MS / 1000} s`);
    for (const l of app.lines.slice(mark)) note(`app: ${l}`);
    // A late paste could land in the next check's box: press nothing more.
    throw new StopRun(`no paste arrived for "${name}", so no more keys are pressed; the remaining checks are skipped.`);
  }
  const ok = expect(got);
  check(name, ok, `read back ${show(target === "#plain" ? got.value : got.html)}`);
  if (!ok) for (const l of app.lines.slice(mark)) note(`app: ${l}`);
  return got;
}

/** Ctrl+Win+Space starts a dictation that keeps going with no key held; the same keys end it. */
async function handsFree(ctx) {
  await aim(ctx, "#plain");
  const mark = app.lines.length;
  const since = (re) => app.lines.slice(mark).some((l) => re.test(l));
  const got = await withClip(ctx.clips.none, ctx.currentWav, async () => {
    await holdKeys({ keys: "Ctrl+Win+Space", ms: 250, title: ctx.title, what: "starting hands-free" });
    await sleep(QUIET_MS);
    const value = await ctx.edge.locator("#plain").inputValue();
    check("hands-free keeps listening after the keys are let go", since(/hotkey: PttDown/) && !since(/hotkey: PttUp/) && value === "", `box ${show(value)}`);
    await holdKeys({ keys: "Ctrl+Win+Space", ms: 250, title: ctx.title, what: "stopping hands-free" });
    return waitForPaste(ctx.edge, "#plain");
  });
  if (!got) {
    check("the same keys end hands-free and paste", false, `nothing arrived within ${PASTE_TIMEOUT_MS / 1000} s`);
    for (const l of app.lines.slice(mark)) note(`app: ${l}`);
    throw new StopRun("hands-free didn't end, so no more keys are pressed; the remaining checks are skipped.");
  }
  check("the same keys end hands-free and paste", got.value.includes("weather"), `read back ${show(got.value)}`);
  check("Space was never typed into the app", got.value === got.value.trim(), `read back ${show(got.value)}`);
}

/** Holds `keys` over the Edge page and checks no dictation starts and nothing is pasted. */
async function nothingHappens(ctx, name, keys) {
  await aim(ctx, "#plain");
  const mark = app.lines.length;
  await withClip(ctx.clips.none, ctx.currentWav, async () => {
    await holdKeys({ keys, ms: HOLD_MS, title: ctx.title, what: name });
    await sleep(QUIET_MS);
  });
  const value = await ctx.edge.locator("#plain").inputValue();
  const started = app.lines.slice(mark).filter((l) => /hotkey: /.test(l));
  check(name, value === "" && started.length === 0, `box ${show(value)}${started.length ? `; app: ${started.join(" | ")}` : ""}`);
}

async function withClip(clip, currentWav, fn) {
  if (clip) fs.copyFileSync(clip.file, currentWav);
  try {
    return await fn();
  } finally {
    fs.rmSync(currentWav, { force: true });
  }
}

/** Holds keys, but only while the right window is in front (else stops the run). `pid`: the
 * window must also belong to that process (Utter's main window). */
async function holdKeys({ keys, ms, title, pid, what }) {
  const args = ["-Keys", keys, "-Milliseconds", String(ms), "-ExpectTitle", title];
  if (pid) args.push("-ProcessId", String(pid));
  // No time limit: killing it mid-hold would leave keys held down.
  const r = await powershell(HOLD_HOTKEY, args, 0);
  if (r.code === 3) throw new Error(`stopped before ${what}: ${r.stderr} No key was pressed.`);
  if (r.code !== 0) throw new Error(`hold-hotkey.ps1 failed (exit ${r.code}) while ${what}: ${r.stderr}`);
}

async function waitForPaste(page, selector) {
  const read = () =>
    page.locator(selector).evaluate((el) => {
      const value = el instanceof HTMLTextAreaElement ? el.value : "";
      return { value, html: el.innerHTML, text: el instanceof HTMLTextAreaElement ? value : el.innerText };
    });
  const deadline = Date.now() + PASTE_TIMEOUT_MS;
  while (Date.now() < deadline) {
    const r = await read();
    if (r.value || r.html.trim()) {
      // Let the whole paste land.
      await sleep(500);
      return read();
    }
    await sleep(200);
  }
  return null;
}

// ---------------------------------------------------------------------------------------------
// The app (the same harness as snippets.mjs)

function startApp({ port, currentWav, dataDir, webviewDir }) {
  const env = {
    ...process.env,
    UTTER_DATA_DIR: dataDir,
    UTTER_TEST_AUDIO: currentWav,
    RUST_LOG: "info,utter_lib=debug,transcribe_cpp=error",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    // Its own WebView2 profile: WebView2 refuses to start a second browser process on a profile
    // already in use (by the installed Utter) with different browser arguments.
    WEBVIEW2_USER_DATA_FOLDER: webviewDir,
  };
  const child = spawn(EXE, [], { env, stdio: ["ignore", "pipe", "pipe"] });
  const started = { child, pid: child.pid, lines: [], exit: null, listeners: new Set() };
  const notify = () => {
    for (const f of started.listeners) f();
  };
  for (const stream of [child.stdout, child.stderr]) {
    let partial = "";
    stream.setEncoding("utf8");
    stream.on("data", (chunk) => {
      const parts = (partial + chunk).split(/\r?\n/);
      partial = parts.pop();
      started.lines.push(...parts.filter((l) => l.trim()).map(stripAnsi));
      notify();
    });
  }
  child.on("exit", (code, signal) => {
    started.exit = { code, signal };
    notify();
  });
  child.on("error", (error) => {
    started.exit = { error };
    notify();
  });
  return started;
}

/** Resolves with the first log line matching `re`; fails with the log if the app exits or time runs out. */
function waitForLine(proc, re, timeoutMs) {
  return new Promise((resolve, reject) => {
    const log = () => (proc.lines.length ? proc.lines.map((l) => `  ${l}`).join("\n") : "  (nothing)");
    const done = () => {
      clearTimeout(timer);
      proc.listeners.delete(look);
    };
    const look = () => {
      const line = proc.lines.find((l) => re.test(l));
      if (line) {
        done();
        resolve(line);
      } else if (proc.lines.some((l) => l.includes("dictation unavailable"))) {
        done();
        reject(new Error(`the app can't dictate. Its log:\n${log()}`));
      } else if (proc.exit) {
        done();
        reject(new Error(`the app exited (${JSON.stringify(proc.exit)}) before it was ready. Its log:\n${log()}`));
      }
    };
    const timer = setTimeout(() => {
      proc.listeners.delete(look);
      reject(new Error(`the app didn't log ${re} within ${timeoutMs / 1000} s. Its log:\n${log()}`));
    }, timeoutMs);
    proc.listeners.add(look);
    look();
  });
}

function killAppSync() {
  if (!app || app.exit) return;
  try {
    // By PID only (and the WebView2 processes it started): never by name, never the installed Utter.
    execFileSync("taskkill", ["/PID", String(app.pid), "/T", "/F"], { stdio: "ignore", windowsHide: true });
  } catch {
    // Already gone.
  }
}

async function stopApp() {
  if (!app) return;
  if (app.exit) {
    console.log(`The test instance (PID ${app.pid}) had already exited: ${JSON.stringify(app.exit)}`);
    return;
  }
  const exited = new Promise((resolve) => app.child.once("exit", resolve));
  killAppSync();
  await Promise.race([exited, sleep(5_000)]);
  console.log(`Stopped the test instance (PID ${app.pid}).`);
}

async function connectCdp(port, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    try {
      return await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 5_000 });
    } catch (e) {
      if (Date.now() > deadline) throw new Error(`couldn't attach to the app's WebView2 on port ${port}: ${e.message}`);
      await sleep(500);
    }
  }
}

/** The main window's page (not the suggestion prompt or the listening pill). */
async function findMainPage(browser, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const pages = browser.contexts().flatMap((c) => c.pages());
    for (const p of pages) {
      if ((await p.locator("nav.sidebar").count().catch(() => 0)) > 0) return p;
    }
    if (Date.now() > deadline) {
      throw new Error(`no page in the app shows the sidebar (pages: ${show(pages.map((p) => p.url()))}). A plain cargo build loads the dev server instead of the built pages: rebuild with ${BUILD_COMMAND}.`);
    }
    await sleep(500);
  }
}

async function makeAudio(dir) {
  const r = await powershell(MAKE_AUDIO, ["-OutDir", dir], 120_000);
  if (r.code !== 0) throw new Error(`make-audio.ps1 failed (exit ${r.code}): ${r.stderr || r.stdout}`);
  const clips = {};
  for (const line of r.stdout.split(/\r?\n/)) {
    const m = /^(\w+)\.wav: (.+)$/.exec(line.trim());
    if (m) clips[m[1]] = { name: m[1], file: path.join(dir, `${m[1]}.wav`), said: m[2] };
  }
  for (const name of ["none", "alone"]) {
    if (!clips[name] || !fs.existsSync(clips[name].file)) throw new Error(`make-audio.ps1 didn't write ${name}.wav: ${r.stdout}`);
  }
  return clips;
}

/** Runs a script in Windows PowerShell; never rejects. `timeoutMs` 0 means no limit. */
function powershell(file, args, timeoutMs) {
  return new Promise((resolve) => {
    execFile(
      "powershell.exe",
      ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", file, ...args],
      { encoding: "utf8", windowsHide: true, timeout: timeoutMs },
      (err, stdout, stderr) => resolve({ code: err ? (typeof err.code === "number" ? err.code : 1) : 0, stdout, stderr: stderr.trim() }),
    );
  });
}

function runningUtters() {
  try {
    const out = execFileSync("tasklist", ["/FI", "IMAGENAME eq utter.exe", "/FO", "CSV", "/NH"], { encoding: "utf8", windowsHide: true });
    return out
      .split(/\r?\n/)
      .filter((l) => l.toLowerCase().startsWith('"utter.exe"'))
      .map((l) => l.split('","')[1]);
  } catch {
    return [];
  }
}

async function cdpAnswers(port) {
  try {
    const r = await fetch(`http://127.0.0.1:${port}/json/version`, { signal: AbortSignal.timeout(1_500) });
    return r.ok;
  } catch {
    return false;
  }
}

function check(name, ok, detail = "") {
  results.push({ name, ok });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? `: ${detail}` : ""}`);
  return ok;
}

function note(text) {
  console.log(`      ${text}`);
}

function section(title) {
  console.log(`\n== ${title}`);
}

function fatal(message) {
  console.error(message);
  return 1;
}

function show(value) {
  return JSON.stringify(value);
}

function stripAnsi(s) {
  return s.replace(/\x1b\[[0-9;]*m/g, "");
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
