// Scripted end-to-end check for Snippets: drives the real built Utter like a user would.
//
//   node scripts/e2e/snippets.mjs --ui-only   the Snippets page only: no key presses, no clipboard
//   node scripts/e2e/snippets.mjs             everything: also dictates into Edge (and Word with --word)
//
// Options: --port <n> (WebView2 remote-debugging port, default 9333), --shots <dir> (screenshots,
// default %TEMP%\utter-e2e-shots), --word (also dictate into Word; off by default).
// Read scripts/e2e/README.md before the full run: it takes over the keyboard and focus.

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
const EXE = path.join(ROOT, "src-tauri", "target", "debug", "utter.exe");
const BUILD_COMMAND = "pnpm tauri build --debug --no-bundle";
const MAKE_AUDIO = path.join(HERE, "make-audio.ps1");
const HOLD_HOTKEY = path.join(HERE, "hold-hotkey.ps1");
const WORD_PASTE = path.join(HERE, "word-paste.ps1");
const TARGETS = path.join(HERE, "targets.html");

/** The app loads the speech model before it says "ready in". */
const READY_TIMEOUT_MS = 180_000;
const PASTE_TIMEOUT_MS = 20_000;
const HOLD_MS = 900;

/** The snippets added through the page, and what the edit turns the first one into. */
const EMAIL = { trigger: "my email", text: "kevin@example.com" };
const SIGNATURE = {
  trigger: "my email signature",
  preview: "Best, Kevin - Builder - Utter (https://example.com)",
  plain: "Best, Kevin\n- Builder\n- Utter (https://example.com)",
};
const EDITED = { trigger: "my work email", text: "kevin@example.org" };

/** Each dictation: the clip said (see make-audio.ps1), where it lands, and what must hold. */
const CASES = [
  { clip: "alone", target: "#plain", problems: (r) => (r.value === SIGNATURE.plain ? [] : [`value ${show(SIGNATURE.plain)}`]) },
  { clip: "alone", target: "#rich", problems: (r) => formatting(r.html, { bold: true }) },
  {
    clip: "mid",
    target: "#rich",
    problems: (r) => [
      ...["Please use", "Best, Kevin", "for this one"].filter((s) => !r.text.includes(s)).map((s) => `text with ${show(s)}`),
      ...formatting(r.html, { bold: false }),
    ],
  },
  {
    clip: "short",
    target: "#plain",
    problems: (r) => [
      ...(r.value.includes(EMAIL.text) ? [] : [`value with ${show(EMAIL.text)}`]),
      ...(r.value.includes("Best, Kevin") ? ['no "Best, Kevin"'] : []),
    ],
  },
  {
    clip: "none",
    target: "#plain",
    problems: (r) => [...(r.value.includes("weather") ? [] : ['value with "weather"']), ...(r.value.includes("Kevin") ? ['no "Kevin"'] : [])],
  },
];

const { values: opts } = parseArgs({
  options: {
    "ui-only": { type: "boolean", default: false },
    word: { type: "boolean", default: false },
    port: { type: "string", default: "9333" },
    shots: { type: "string" },
    help: { type: "boolean", short: "h", default: false },
  },
});

/** Ends the run early after a FAIL that is already recorded: no more key presses, straight to
 * shutdown. (Declared up here: `main` runs before the end of the file is evaluated.) */
class StopRun extends Error {}

const results = [];
const shotsTaken = [];
/** Clips actually dictated (hotkey sent), in order. */
const dictated = [];
/** The test instance this script started; the only process it ever stops. */
let app = null;

process.on("SIGINT", () => {
  console.log("\nInterrupted: stopping the test instance.");
  killAppSync();
  process.exit(130);
});
process.on("exit", killAppSync);

if (opts.help) {
  console.log("Usage: node scripts/e2e/snippets.mjs [--ui-only] [--word] [--port 9333] [--shots <dir>]");
  process.exit(0);
}
process.exit(await main());

async function main() {
  const uiOnly = opts["ui-only"];
  const port = Number(opts.port);
  if (!Number.isInteger(port) || port < 1024 || port > 65535) return fatal(`--port must be a number from 1024 to 65535, not ${show(opts.port)}.`);
  const shotsDir = path.resolve(opts.shots ?? path.join(os.tmpdir(), "utter-e2e-shots"));

  console.log(`Utter Snippets end-to-end check: ${uiOnly ? "--ui-only (Snippets page only; no key presses, no clipboard)" : "full run"}`);
  if (uiOnly && opts.word) console.log("--word is ignored with --ui-only.");

  // 1. The build, and what else is running.
  if (!fs.existsSync(EXE)) return fatal(`${EXE} is missing. Build it first: ${BUILD_COMMAND}`);
  console.log(`App: ${EXE} (built ${fs.statSync(EXE).mtime.toLocaleString()})`);
  const others = runningUtters();
  if (others.length) warnOtherUtter(others, uiOnly);
  if (await cdpAnswers(port)) return fatal(`Something already answers on port ${port} (a browser or app with remote debugging on). Pick a free port with --port.`);

  fs.mkdirSync(shotsDir, { recursive: true });
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "utter-e2e-"));
  const dirs = { audio: path.join(tmp, "audio"), data: path.join(tmp, "data"), webview: path.join(tmp, "webview2") };
  for (const d of Object.values(dirs)) fs.mkdirSync(d, { recursive: true });
  // Only the full run ever creates this file, one clip at a time.
  const currentWav = path.join(tmp, "current.wav");

  let cdp = null;
  let edgeBrowser = null;
  const pageErrors = [];
  try {
    // 2. Audio, then the app in test mode with its own database and WebView2 profile.
    section("Starting");
    const clips = await makeAudio(dirs.audio);
    console.log(`Clips: ${Object.values(clips).map((c) => `${c.name}.wav ${show(c.said)}`).join(", ")}`);
    app = startApp({ port, currentWav, dataDir: dirs.data, webviewDir: dirs.webview });
    console.log(`Started the test instance (PID ${app.pid}); waiting for the speech model to load.`);
    const ready = await waitForLine(app, /ready in (\d+) ms/, READY_TIMEOUT_MS);
    const testMode = app.lines.some((l) => l.includes("TEST MODE"));
    check("app started in test mode", testMode, `${ready.trim().replace(/^.*?(ready in)/, "$1")}; audio from ${currentWav}`);

    // 3. The Snippets page, over the WebView2 debugging port.
    cdp = await connectCdp(port, 30_000);
    const page = await findMainPage(cdp, 30_000);
    page.on("pageerror", (e) => pageErrors.push(`uncaught: ${e.message}`));
    page.on("console", (m) => m.type() === "error" && pageErrors.push(`console: ${m.text()}`));
    const ownProfile = fs.readdirSync(dirs.webview).length > 0;
    check("test instance has its own WebView2 profile", ownProfile, ownProfile ? dirs.webview : `nothing was written to ${dirs.webview}`);

    section("Snippets page");
    await addSnippets(page, shotsDir);

    if (!uiOnly) {
      // 4–5. Dictate into Edge.
      section("Dictating into Edge (keyboard and focus in use: please don't touch anything)");
      edgeBrowser = await chromium.launch({ channel: "msedge", headless: false });
      const edge = await edgeBrowser.newPage({ viewport: null });
      await edge.goto(pathToFileURL(TARGETS).href);
      const title = `Utter e2e targets ${randomUUID().slice(0, 8)}`;
      await edge.evaluate((t) => (document.title = t), title);
      for (const c of CASES) await dictateIntoEdge(edge, title, clips[c.clip], c, currentWav);
      await edgeBrowser.close();
      edgeBrowser = null;

      // 6. Word.
      section("Word");
      if (opts.word) await dictateIntoWord(clips.alone, currentWav);
      else console.log("Word: skipped (off by default; pass --word to include it)");
    }

    // The editor round trip, an edit and a delete, through the page.
    section("Edit and delete");
    await editAndDelete(page, shotsDir);

    // 7. History and stats.
    section("Home");
    await checkHome(page, shotsDir);
  } catch (e) {
    if (e instanceof StopRun) console.log(`\nStopping early: ${e.message}`);
    else check("run finished", false, e.message);
  } finally {
    // 8. Close everything this script opened.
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
  if (pageErrors.length) {
    console.log("\nPage errors:");
    for (const l of pageErrors) console.log(`  ${l}`);
  }
  if (shotsTaken.length) {
    console.log("\nScreenshots:");
    for (const f of shotsTaken) console.log(`  ${f}`);
  }
  if (dictated.length) {
    console.log(
      "\nNOTE: this run overwrote the clipboard. Utter put back text it found there, but anything else that was on it (an image, copied files) is gone, and a paste that didn't land leaves the test text on it.",
    );
  }
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed} passed, ${failed} failed.`);
  return failed ? 1 : 0;
}

// ---------------------------------------------------------------------------------------------
// The Snippets page

async function addSnippets(page, shotsDir) {
  await page.locator("nav.sidebar").getByRole("button", { name: "Snippets", exact: true }).click();
  await page.getByRole("heading", { level: 1, name: "Snippets" }).waitFor();

  // A plain one: my email -> kevin@example.com (no trailing space, so nothing autolinks it).
  let dialog = await openAddDialog(page);
  await dialog.getByTestId("snippet-trigger").fill(EMAIL.trigger);
  await clickEditor(dialog);
  await typeText(page, EMAIL.text);
  const plainHtml = await editorHtml(dialog);
  await saveDialog(dialog);
  let rows = await waitForRows(page, (r) => r.some((x) => x.trigger === EMAIL.trigger));
  const email = rows.find((r) => r.trigger === EMAIL.trigger);
  check(
    `added "${EMAIL.trigger}"`,
    email?.preview === EMAIL.text && !plainHtml.includes("<a"),
    `preview ${show(email?.preview)}${plainHtml.includes("<a") ? `, but the editor linked it: ${show(plainHtml)}` : ""}`,
  );

  // A formatted one: "Best, **Kevin**", then a bulleted list: "Builder", and "Utter" linked.
  dialog = await openAddDialog(page);
  await dialog.getByTestId("snippet-trigger").fill(SIGNATURE.trigger);
  await clickEditor(dialog);
  await typeText(page, "Best, ");
  await toolbar(page, dialog, "Bold");
  await typeText(page, "Kevin");
  await toolbar(page, dialog, "Bold");
  await page.keyboard.press("Enter");
  await toolbar(page, dialog, "Bulleted list");
  await typeText(page, "Builder");
  await page.keyboard.press("Enter");
  await toolbar(page, dialog, "Link");
  await dialog.locator("#snippet-link-text").fill("Utter");
  await dialog.locator("#snippet-link-url").fill("https://example.com");
  await dialog.getByRole("button", { name: "Apply", exact: true }).click();
  await afterFrame(page);
  const html = await editorHtml(dialog);
  const missing = formatting(html, { bold: true });
  check("formatted expansion typed into the editor", missing.length === 0, missing.length ? `missing ${missing.join(", ")}; editor HTML ${show(html)}` : "bold Kevin, two list items, link");
  await shot(page, shotsDir, "1-add-dialog-formatted.png");
  await saveDialog(dialog);
  rows = await waitForRows(page, (r) => r.some((x) => x.trigger === SIGNATURE.trigger));
  const signature = rows.find((r) => r.trigger === SIGNATURE.trigger);
  check(`added "${SIGNATURE.trigger}"`, signature?.preview === SIGNATURE.preview, `preview ${show(signature?.preview)}`);
  const both = rows.length === 2 && rows.some((r) => r.trigger === EMAIL.trigger) && signature !== undefined;
  check("both snippets listed", both, `rows ${show(rows.map((r) => r.trigger))}`);
  await shot(page, shotsDir, "2-snippets-list.png");

  // The same trigger again, written differently, is refused and the dialog stays open.
  dialog = await openAddDialog(page);
  await dialog.getByTestId("snippet-trigger").fill("My Email.");
  await clickEditor(dialog);
  await typeText(page, EDITED.text);
  await dialog.getByTestId("snippet-save").click();
  const error = await dialog
    .getByTestId("snippet-error")
    .textContent({ timeout: 10_000 })
    .catch(() => null);
  const stillOpen = await dialog.isVisible();
  if (stillOpen) await cancelDialog(dialog);
  rows = await readRows(page);
  check(
    'adding "My Email." again is refused',
    Boolean(error?.includes("already exists")) && stillOpen && rows.length === 2,
    `error ${show(error)}${stillOpen ? "" : "; the dialog closed"}; ${rows.length} rows`,
  );
}

async function editAndDelete(page, shotsDir) {
  // The saved formatting comes back in the edit dialog.
  let dialog = await openEditDialog(page, SIGNATURE.trigger);
  const heading = await dialog.locator("h2").textContent();
  const trigger = await dialog.getByTestId("snippet-trigger").inputValue();
  const html = await editorHtml(dialog);
  const missing = formatting(html, { bold: true });
  check(
    `edit dialog opens "${SIGNATURE.trigger}" with its formatting`,
    heading === "Edit snippet" && trigger === SIGNATURE.trigger && missing.length === 0,
    `title ${show(heading)}, trigger ${show(trigger)}${missing.length ? `; missing ${missing.join(", ")}; editor HTML ${show(html)}` : ""}`,
  );
  await cancelDialog(dialog);

  // Edit "my email": a new trigger and new text.
  dialog = await openEditDialog(page, EMAIL.trigger);
  await dialog.getByTestId("snippet-trigger").fill(EDITED.trigger);
  await clickEditor(dialog);
  await page.keyboard.press("Control+A");
  await typeText(page, EDITED.text);
  await saveDialog(dialog);
  let rows = await waitForRows(page, (r) => r.some((x) => x.trigger === EDITED.trigger));
  const edited = rows.find((r) => r.trigger === EDITED.trigger);
  check(
    `edited "${EMAIL.trigger}" into "${EDITED.trigger}"`,
    edited?.preview === EDITED.text && rows.length === 2 && !rows.some((r) => r.trigger === EMAIL.trigger),
    `rows ${show(rows)}`,
  );

  // Delete asks first; Cancel keeps it, "Yes, delete it" removes it.
  const row = rowFor(page, EDITED.trigger);
  const confirm = row.locator(".confirm");
  await row.hover();
  await row.getByRole("button", { name: `Delete ${EDITED.trigger}`, exact: true }).click();
  await confirm.waitFor();
  const question = await confirm.locator("span").textContent();
  await confirm.getByRole("button", { name: "Cancel", exact: true }).click();
  await confirm.waitFor({ state: "detached" });
  rows = await readRows(page);
  check("delete asks first; Cancel keeps the snippet", question === `Delete “${EDITED.trigger}”?` && rows.length === 2, `asked ${show(question)}; ${rows.length} rows after Cancel`);

  await row.hover();
  await row.getByRole("button", { name: `Delete ${EDITED.trigger}`, exact: true }).click();
  await confirm.waitFor();
  await shot(page, shotsDir, "3-delete-confirm.png");
  await confirm.getByRole("button", { name: "Yes, delete it", exact: true }).click();
  rows = await waitForRows(page, (r) => !r.some((x) => x.trigger === EDITED.trigger));
  check(`deleted "${EDITED.trigger}"`, rows.length === 1 && rows[0].trigger === SIGNATURE.trigger, `rows ${show(rows.map((r) => r.trigger))}`);
}

async function openAddDialog(page) {
  await page.getByTestId("snippets-add").click();
  const dialog = page.locator("dialog.snippet-dialog");
  await dialog.waitFor();
  return dialog;
}

async function openEditDialog(page, trigger) {
  const row = rowFor(page, trigger);
  // The row's buttons show on hover, like a person would see them.
  await row.hover();
  await row.getByRole("button", { name: `Edit ${trigger}`, exact: true }).click();
  const dialog = page.locator("dialog.snippet-dialog");
  await dialog.waitFor();
  return dialog;
}

async function saveDialog(dialog) {
  await dialog.getByTestId("snippet-save").click();
  try {
    await dialog.waitFor({ state: "detached", timeout: 10_000 });
  } catch {
    const error = await dialog
      .getByTestId("snippet-error")
      .textContent({ timeout: 500 })
      .catch(() => null);
    throw new Error(`the snippet dialog didn't close after saving${error ? `: ${error}` : ""}`);
  }
}

async function cancelDialog(dialog) {
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
}

async function clickEditor(dialog) {
  await dialog.getByTestId("snippet-editor").click();
}

async function toolbar(page, dialog, label) {
  await dialog.getByRole("button", { name: label, exact: true }).click();
  // TipTap puts focus back in the editor a frame after a toolbar action.
  await afterFrame(page);
}

/** Types at the cursor, after checking the editor has the focus (keys must not land elsewhere). */
async function typeText(page, text) {
  await afterFrame(page);
  const inEditor = await page.evaluate(() => Boolean(document.activeElement?.closest('[data-testid="snippet-editor"]')));
  if (!inEditor) throw new Error(`the expansion editor doesn't have the focus; not typing ${show(text)}`);
  await page.keyboard.type(text);
}

function editorHtml(dialog) {
  return dialog.getByTestId("snippet-editor").innerHTML();
}

function rowFor(page, trigger) {
  return page.getByTestId("snippet-row").filter({ has: page.locator(".snippet-trigger").getByText(trigger, { exact: true }) });
}

function readRows(page) {
  return page.getByTestId("snippet-row").evaluateAll((rows) =>
    rows.map((r) => ({
      trigger: r.querySelector(".snippet-trigger")?.textContent ?? "",
      preview: r.querySelector(".snippet-preview")?.textContent ?? "",
    })),
  );
}

/** The list once `ready(rows)` holds, or as it is after 5 s. */
async function waitForRows(page, ready) {
  const deadline = Date.now() + 5_000;
  let rows = await readRows(page);
  while (!ready(rows) && Date.now() < deadline) {
    await sleep(100);
    rows = await readRows(page);
  }
  return rows;
}

/** What's missing from pasted or edited HTML: bold "Kevin" (when asked), two list items, the link. */
function formatting(html, { bold }) {
  const missing = [];
  if (bold && !/<(strong|b)\b[^>]*>(?:<[^>]+>)*\s*Kevin\s*(?:<\/[^>]+>)*<\/(strong|b)>/i.test(html)) missing.push("bold Kevin");
  const items = (html.match(/<li\b/gi) ?? []).length;
  if (items !== 2) missing.push(`two list items (found ${items})`);
  if (!/<a\b[^>]*\bhref="https:\/\/example\.com/i.test(html)) missing.push("a link to https://example.com");
  return missing;
}

// ---------------------------------------------------------------------------------------------
// Dictation (full run only)

async function dictateIntoEdge(edge, title, clip, c, currentWav) {
  const name = `dictate ${clip.name}.wav into ${c.target}`;
  await edge.evaluate(() => {
    document.querySelector("#plain").value = "";
    document.querySelector("#rich").innerHTML = "";
  });
  const target = edge.locator(c.target);
  await target.focus();
  await edge.bringToFront();
  await target.focus();
  await sleep(300);

  const mark = app.lines.length;
  const got = await withClip(clip, currentWav, async () => {
    await holdHotkey(title, `dictating ${clip.name}.wav into Edge`);
    dictated.push(clip);
    return waitForPaste(edge, c.target);
  });
  if (!got) {
    check(name, false, `nothing arrived within ${PASTE_TIMEOUT_MS / 1000} s`);
    for (const l of app.lines.slice(mark)) note(`app: ${l}`);
    // A late paste could land in the next case's box: press nothing more, go straight to shutdown.
    throw new StopRun(`no paste arrived for ${clip.name}.wav, so no more keys are pressed; the remaining checks are skipped.`);
  }
  const problems = c.problems(got);
  const readBack = c.target === "#plain" ? got.value : got.html;
  check(name, problems.length === 0, `${problems.length ? `expected ${problems.join("; ")}; ` : ""}read back ${show(readBack)}`);
  if (problems.length) for (const l of app.lines.slice(mark)) note(`app: ${l}`);
}

async function dictateIntoWord(clip, currentWav) {
  const r = await withClip(clip, currentWav, () =>
    powershell(WORD_PASTE, ["-Milliseconds", String(HOLD_MS), "-TimeoutSeconds", String(PASTE_TIMEOUT_MS / 1000)], 180_000),
  );
  let out;
  try {
    out = JSON.parse(r.stdout.trim().split(/\r?\n/).pop());
  } catch {
    check("Word", false, `word-paste.ps1 printed no result (exit ${r.code}): ${r.stderr || r.stdout}`);
    return;
  }
  if (!out.installed) {
    console.log("Word not installed: skipped");
    return;
  }
  if (out.hotkeyExit === 3) {
    throw new Error(`stopped before dictating into Word: its document wasn't the foreground window, so no key was pressed. ${r.stderr}`);
  }
  if (out.hotkeyExit === 0) dictated.push(clip);
  if (out.error || out.hotkeyExit !== 0) {
    check("Word", false, `${out.error ?? `hold-hotkey.ps1 exited ${out.hotkeyExit}`} ${r.stderr}`.trim());
    return;
  }
  const links = [].concat(out.hyperlinks ?? []);
  check("Word: Kevin is bold", out.kevinBold === true, `read ${show(out.kevinBold)}; text ${show(out.text)}`);
  check("Word: two list paragraphs", out.listParagraphs === 2, `read ${out.listParagraphs}`);
  check("Word: link to https://example.com", links.some((a) => String(a).startsWith("https://example.com")), `read ${show(links)}`);
  console.log(`INFO  Word: the paste arrived in ${show(out.pasteFont)}; the document's default font is ${show(out.defaultFont)} (design call 10)`);
}

/** Puts the clip where the test app reads it, runs `fn`, then removes it again: between
 * dictations there is no audio, so a real Ctrl+Win can't make the test app paste anything. */
async function withClip(clip, currentWav, fn) {
  fs.copyFileSync(clip.file, currentWav);
  try {
    return await fn();
  } finally {
    fs.rmSync(currentWav, { force: true });
  }
}

/** Holds the hotkey, but only while the window titled `title` is in front (else stops the run). */
async function holdHotkey(title, what) {
  // No time limit: killing it mid-hold would leave Ctrl and Win held down.
  const r = await powershell(HOLD_HOTKEY, ["-Milliseconds", String(HOLD_MS), "-ExpectTitle", title], 0);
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

/** History and stats on Home. With --ui-only nothing was dictated, so the test database must show
 * none of it (which also shows the test copy isn't reading your real history). */
async function checkHome(page, shotsDir) {
  await page.locator("nav.sidebar").getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("heading", { level: 1, name: "Welcome back" }).waitFor();
  // The list (or its empty state) and the stats load separately.
  await page.locator("li.entry, .home .empty").first().waitFor();
  const rows = page.locator("li.entry");
  const totalWords = page.locator(".stats .stat").filter({ hasText: "Total words" }).locator(".stat-value");
  const deadline = Date.now() + 10_000;
  while (((await rows.count()) < dictated.length || (await totalWords.innerText()) === "–") && Date.now() < deadline) await sleep(200);
  await sleep(500);

  const texts = (await page.locator("li.entry .entry-text").allInnerTexts()).map((t) => t.trim());
  const tags = await page.getByTestId("history-snippet-tag").count();
  const totalText = await totalWords.innerText();
  const total = /\d/.test(totalText) ? Number(totalText.replace(/\D/g, "")) : NaN;
  const fired = dictated.filter((c) => c.name !== "none").length;
  const spoken = dictated.reduce((n, c) => n + c.words, 0);
  const pasted = texts.reduce((n, t) => n + t.split(/\s+/).filter(Boolean).length, 0);

  check("Home lists every dictation", texts.length === dictated.length, `${texts.length} rows, expected ${dictated.length}: ${show(texts)}`);
  check("rows where a snippet fired carry the snippet tag", tags === fired, `${tags} tagged, expected ${fired}`);
  check(
    "total words count what was said, not what was pasted",
    total === spoken,
    `Home shows ${show(totalText)}; said ${spoken}${dictated.length ? ` (${dictated.map((c) => c.words).join(" + ")})` : ""}; pasted ${pasted}`,
  );
  await shot(page, shotsDir, "4-home-history.png");
}

// ---------------------------------------------------------------------------------------------
// The app process

function startApp({ port, currentWav, dataDir, webviewDir }) {
  const env = {
    ...process.env,
    UTTER_DATA_DIR: dataDir,
    UTTER_TEST_AUDIO: currentWav,
    RUST_LOG: "info",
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
      const urls = pages.map((p) => p.url());
      // A plain cargo build (cargo build, or cargo test, which rebuilds the same exe) loads the
      // Vite dev server instead of the built pages; with no dev server running, the pages fail.
      const hint = urls.some((u) => u.includes("localhost:1420") || u.startsWith("chrome-error:"))
        ? ` The pages didn't load: this utter.exe was most likely built by plain cargo (cargo test rebuilds it too), so it looks for the dev server. Rebuild with ${BUILD_COMMAND}.`
        : "";
      throw new Error(`no page in the app shows the sidebar. Pages: ${show(urls)}.${hint}`);
    }
    await sleep(500);
  }
}

// ---------------------------------------------------------------------------------------------
// Small helpers

async function makeAudio(dir) {
  const r = await powershell(MAKE_AUDIO, ["-OutDir", dir], 120_000);
  if (r.code !== 0) throw new Error(`make-audio.ps1 failed (exit ${r.code}): ${r.stderr || r.stdout}`);
  const clips = {};
  for (const line of r.stdout.split(/\r?\n/)) {
    const m = /^(\w+)\.wav: (.+)$/.exec(line.trim());
    if (m) clips[m[1]] = { name: m[1], file: path.join(dir, `${m[1]}.wav`), said: m[2], words: m[2].split(/\s+/).filter(Boolean).length };
  }
  for (const name of new Set(CASES.map((c) => c.clip))) {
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

function warnOtherUtter(pids, uiOnly) {
  const bar = "!".repeat(96);
  console.log(`\n${bar}`);
  console.log(`!! Another Utter is running (utter.exe, PID ${pids.join(", ")}): most likely your installed Utter.`);
  console.log("!! This check starts its own separate copy and leaves that one alone. The installed Utter ignores");
  console.log("!! scripted key presses, so it won't take part, but it still reacts to your real Ctrl+Win:");
  console.log("!! please don't dictate until this run has finished.");
  if (uiOnly) console.log("!! (--ui-only presses no keys; the test copy has no audio, so a real Ctrl+Win pastes nothing from it.)");
  console.log(`${bar}\n`);
}

async function cdpAnswers(port) {
  try {
    const r = await fetch(`http://127.0.0.1:${port}/json/version`, { signal: AbortSignal.timeout(1_500) });
    return r.ok;
  } catch {
    return false;
  }
}

async function shot(page, dir, name) {
  const file = path.join(dir, name);
  try {
    await page.screenshot({ path: file, timeout: 15_000 });
    shotsTaken.push(file);
  } catch (e) {
    check(`screenshot ${name}`, false, e.message);
  }
}

/** Two animation frames (or 250 ms, if the window isn't painting). */
function afterFrame(page) {
  return page.evaluate(
    () =>
      new Promise((resolve) => {
        requestAnimationFrame(() => requestAnimationFrame(resolve));
        setTimeout(resolve, 250);
      }),
  );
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
