# Wispr Flow: what it is, what it does, and what a free Windows clone should copy

Researched 2026-12-07. Primary sources first (wisprflow.ai, docs.wisprflow.ai help center, Wispr engineering/research posts, changelog), then press, Hacker News, GitHub. Every claim has a source link. "Unverified" means I could not confirm it from a primary source or a source I read directly.

Caveats on sources:
- Reddit could not be fetched from this environment (blocked), so Reddit sentiment below comes second-hand through review sites. Treat it accordingly.
- Many "Wispr Flow review" and "alternatives" pages are written by competitors (Spokenly, Voibe, Willow, OpenWhispr). I flag these when I use them.
- Wispr's Trustpilot profile is currently removed: "has been removed because it goes against our guidelines" (https://www.trustpilot.com/review/wisprflow.ai). The often-quoted "2.7/5 Trustpilot" figure comes from a competitor's post (https://spokenly.app/blog/wispr-flow-review) and can't be checked now.

---

## 1. Core UX

### Triggering dictation

Default desktop shortcuts, from the help center (https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free, https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation, https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode, https://docs.wisprflow.ai/articles/4048537120-what-to-expect-from-flow-accuracy-and-known-limitations, https://docs.wisprflow.ai/articles/9618237082-using-the-scratchpad-to-save-and-edit-notes, https://docs.wisprflow.ai/articles/8068950331-how-to-use-transforms-beta):

| Action | Mac | Windows |
|---|---|---|
| Push-to-talk (hold) | Fn (Ctrl+Opt on Macs without an Apple Fn key) | **Ctrl+Win** |
| Hands-free (toggle) | Fn+Space | **Ctrl+Win+Space** |
| Hands-free via double-tap | double-press push-to-talk within 0.5 s | same |
| Command Mode (hold) | Fn+Ctrl | **Ctrl+Win+Alt** |
| Paste last transcript | Cmd+Ctrl+V | **Shift+Alt+Z** |
| Cancel | Esc | Esc |
| Scratchpad | Opt+S | Win+Alt+S |
| Transforms: Polish / Prompt Engineer | Opt+1 / Opt+2 | Win+Alt+1 / Win+Alt+2 |

Behavior details:
- Push-to-talk records while held and pastes on release. A press shorter than about half a second doesn't paste (https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation).
- Hands-free stops when you press the shortcut again or click the stop (■) icon on the Flow Bar. A quick repeated tap cancels instead (https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free).
- Session length is up to 20 minutes on desktop, with a warning at 19. Android allows 5 minutes (https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation).
- Shortcuts are customizable. Each shortcut can use up to 3 keys and each action up to 4 shortcuts, and modifier-only bindings work. Caps Lock alone is allowed only for push-to-talk or hands-free. You can't use a single letter or number, mix left and right versions of the same modifier, or use reserved combos such as Ctrl+C, Ctrl+V, Alt+Tab, Alt+F4 or F5 on Windows. Mouse buttons can be assigned: on Windows, only middle click and Mouse 4/5. An assigned mouse button is swallowed and doesn't reach other apps (https://docs.wisprflow.ai/articles/2612050838-supported-unsupported-keyboard-hotkey-shortcuts).

### Where text goes

- It works in any app's focused text field with no plugins ("Flow works anywhere you can type", https://wisprflow.ai/).
- **Insertion is a clipboard paste.** Flow "briefly uses the clipboard, then restores your previous copy after an app takes the text". If insertion fails, the transcript stays on the clipboard (https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation). In a busy app the dictation can sit on the clipboard for up to about 7 seconds (https://docs.wisprflow.ai/articles/4048537120-what-to-expect-from-flow-accuracy-and-known-limitations).
- On Windows, Flow pastes with **Shift+Insert instead of Ctrl+V** when Cursor, VS Code or Windsurf is in front (https://docs.wisprflow.ai/articles/6434410694-use-flow-with-cursor-vs-code-and-other-ides).
- Text doesn't stream in while you speak. The full cleaned text is pasted on release. This comes from a third-party UX teardown (https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md) and is consistent with the help center's description. A Handy user on HN asked for streaming as a missing feature in that app too (https://news.ycombinator.com/item?id=47040375).
- With Command Mode and no focused editable field, the result appears in a notification and is copied to the clipboard (https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode).

### Latency

- Wispr's stated target is under 700 ms from end of speech to text on screen. The budget is under 200 ms for ASR, under 200 ms for the LLM and up to 200 ms for network (CTO Sahaj Garg, 2025-09-26, https://wisprflow.ai/research/technical-challenges). Baseten's case study says the Llama cleanup step must "consistently process and generate 100+ tokens in under 250 milliseconds" (https://www.baseten.co/resources/customers/wispr-flow/).
- After Canto-1 shipped, the share of dictations taking over 1 s fell 54% on desktop and 37% on mobile (2026-11-09, https://wisprflow.ai/canto-1-results). Changelog, 2026-07-09: "Dictation latency is down 30% since the start of the year" (https://wisprflow.ai/whats-new).
- Long dictations are split into parts, each with its own processing time, so they take longer to finish. Less common languages add "roughly a second" (https://docs.wisprflow.ai/articles/4048537120-what-to-expect-from-flow-accuracy-and-known-limitations).
- No independent latency measurements were found (unverified).

### Flow Bar (floating indicator)

- A small floating bar, shown by default, that you can move and dock (https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop). Clicking it starts dictation. In hands-free mode it shows a stop (■) icon and an X to cancel. After a cancel, a notice offers Undo (https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free). Push-to-talk "has no stop or cancel button on the Flow Bar" (https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation).
- Visual description from the third-party teardown: bottom-center pill, white vertical bars that move with mic level while listening, a start ping, and no separate "thinking" spinner (https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md; not an official source).
- Sounds: "Dictation and notification sounds" are on by default and can be turned off under Settings → System → Sound (https://docs.wisprflow.ai/articles/9192039587-using-wispr-flow-discreetly-microphone-guide).
- Android uses a floating "Flow Bubble" instead, hidden in password fields and banking apps (https://docs.wisprflow.ai/articles/2772472373-what-is-flow).
- History and a word count are kept for each dictation. A Usage tab shows stats (https://docs.wisprflow.ai/articles/2772472373-what-is-flow).

---

## 2. AI features beyond raw transcription

| Feature | What it does | Source |
|---|---|---|
| **Auto Cleanup** (filler removal) | Three levels. **None** pastes the raw transcript with filler words and false starts. **Light (default)** removes filler words and fixes grammar. **Medium** may also reword for clarity and concision. The old High and Full levels were retired. Mac and Windows. | https://docs.wisprflow.ai/articles/4283510616-auto-cleanup-control-how-much-flow-edits-your-dictation-beta |
| **Smart Formatting** | On by default. Handles punctuation and capitalization, and turns spoken sequences ("one… two…" or "first… second…") into lists. Spoken punctuation ("period", "comma", "new line", "new paragraph", "em dash") overrides the automatic punctuation, and it avoids inserting em dashes on its own. It does not fix misheard words. | https://docs.wisprflow.ai/articles/5373093536-how-do-i-use-smart-formatting-and-backtrack |
| **Backtrack** (self-correction) | Triggered by "actually", "scratch that", "never mind", or simply restating. "Let's do coffee at 2 actually 3" becomes "Let's do coffee at 3." "I actually enjoyed the movie" is left alone. | same |
| **Flow Styles** (per-app tone) | The app sets the category: Personal messages, Work messages, Email or Other. Styles are Formal, Casual, Very casual (Personal only, no capitals) and Excited! (more exclamation marks). Mac and Windows default to Formal for everything. Casual drops the final period in messengers. **English only.** | https://docs.wisprflow.ai/articles/2368263928-how-to-setup-flow-styles |
| **Personal dictionary** | Add words by hand, or use "Correct a misspelling" entries that map a wrong spelling to the right one. Up to 60 characters per entry. CSV import of up to 1,000 items. Syncs across devices, and team dictionaries are shared. Canto-2 is "trained to use them only when they're said". The help article doesn't describe automatic learning from your edits. The homepage says Flow "learns your unique words and names automatically", and the CTO post describes corrections being captured on-device. | https://docs.wisprflow.ai/articles/4052411709-teach-flow-your-words-with-the-dictionary, https://wisprflow.ai/post/introducing-canto-2, https://wisprflow.ai/, https://wisprflow.ai/research/technical-challenges |
| **Snippets** | Speak a trigger phrase and saved text replaces it. Expansions are up to 4,000 characters on desktop, support bold, italic, lists and links, and are static (no date variables). Available on every plan. | https://docs.wisprflow.ai/articles/5784437944-create-and-use-snippets |
| **Command Mode** (voice editing) | Hold Ctrl+Win+Alt and speak an instruction. With text selected, the result replaces the selection ("make this more concise", "turn into bullets", "translate to Spanish"). With nothing selected, it inserts at the cursor ("reply saying I can do Thursday"). Web questions open Perplexity. **Paid plans only, off by default (Settings → Experimental).** On Windows, if Flow can't read the selection it falls back to copying it. | https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode |
| **Transforms** | Select text and press a hotkey for a fixed rewrite. **Polish** (Win+Alt+1) applies concise, clarity, reordering, structure and tone-keeping rules. **Prompt Engineer** (Win+Alt+2) turns rambling into a structured AI prompt. Up to 8 custom prompts, each with its own hotkey and up to 5 writing samples, on 1–3,000 words of input. Launched 2026-05-01. | https://docs.wisprflow.ai/articles/8068950331-how-to-use-transforms-beta, https://wisprflow.ai/whats-new |
| **Scratchpad** | A tabbed rich-text notes window for drafting by voice, opened with Win+Alt+S. Beta. | https://docs.wisprflow.ai/articles/9618237082-using-the-scratchpad-to-save-and-edit-notes |
| **Developer ("Vibe coding") features** | Variable recognition reads visible identifiers in the IDE: Cursor, Windsurf and VS Code, with VS Code's screen-reader mode required. File tagging: saying "index dot ts" inserts @index.ts in the Cursor or Windsurf chat. | https://docs.wisprflow.ai/articles/6434410694-use-flow-with-cursor-vs-code-and-other-ides |
| **Multilingual** | "100+ languages". 23 can be auto-detected, and the rest must be selected. Language is detected once per dictation, so there is no mid-sentence switching, except via an explicit Hinglish option. Full punctuation and capitalization cover 33 languages. Canto-2 has "leading accuracy" in 14. | https://docs.wisprflow.ai/articles/3191899797-use-flow-with-multiple-languages, https://docs.wisprflow.ai/articles/4048537120-what-to-expect-from-flow-accuracy-and-known-limitations, https://wisprflow.ai/ |
| **Whisper / quiet speech** | **There is no dedicated "whisper mode" toggle** in the help center. The guidance is to move the mic closer and speak softly. The CEO told Computerworld it "can pick up quiet speech". | https://docs.wisprflow.ai/articles/9192039587-using-wispr-flow-discreetly-microphone-guide, https://www.computerworld.com/article/4107331/wispr-ceo-interview-post-keyboard-office.html |
| **Notetaker** (new, explains the rising Trends query) | A meeting recorder with **no bot**: it captures system audio and produces a transcript with named speakers, a summary, and action items. Works with Zoom, Meet, Teams and Slack huddles. Launched on Mac 2026-08-05, Windows 2026-09-15 (21 languages) and iOS 2026-11-19 (in-person meetings only). Android is "coming soon". Includes Ask Wispr chat over meetings, an MCP server for Claude, ChatGPT and Gemini, and imports from Granola, Otter and Zoom. On Windows it needs 16 GB RAM. | https://wisprflow.ai/whats-new, https://wisprflow.ai/post/notetaker-on-windows, https://9to5mac.com/2026/08/05/wispr-flow-takes-on-ai-meeting-assistants-with-notetaker-its-first-product-beyond-dictation/, https://docs.wisprflow.ai/articles/1036674442-supported-devices-and-system-requirements |
| **Android** (the other rising query) | Launched 2026-02-23. Uses a floating Flow Bubble over any app. Free-plan word limits are pooled with iPhone. | https://www.techcrunch.com/2026/02/23/wispr-flow-launches-an-android-app-for-ai-powered-dictation/, https://docs.wisprflow.ai/articles/9559327591-flow-plans-and-what-s-included |
| Other | Auto-mutes music while dictating (macOS). Retry for failed transcriptions. Audio file upload is covered by a help article that I did not read. Planned "Wispr Actions" for voice-driven tasks. | https://docs.wisprflow.ai/llms.txt, https://www.computerworld.com/article/4107331/wispr-ceo-interview-post-keyboard-office.html |

---

## 3. How it works technically

**Cloud only. There is no offline mode.** "An internet connection is required." Recording can't even start while offline (https://docs.wisprflow.ai/articles/4048537120-what-to-expect-from-flow-accuracy-and-known-limitations, https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation). Only Notetaker has offline *recording* (https://docs.wisprflow.ai/llms.txt).

**Pipeline:** ASR, then LLM formatting and interpretation, all in the cloud. Context-conditioned ASR uses "speaker qualities, surrounding context, and individual history". Edits are captured on-device, and "a local RL policy" learns style preferences. "Most personalization data must live on a user's device" (https://wisprflow.ai/research/technical-challenges, 2025-09-26).

**Models, as stated publicly:**
- **ASR, before Sep 2026:** Flow ran several speech recognizers on each dictation and used the best result. Vendors weren't named (https://wisprflow.ai/canto-1-results). Comparisons in the changelog mention Google, OpenAI, AssemblyAI and Deepgram (https://wisprflow.ai/whats-new). Whether those were the ensemble vendors is unverified.
- **Canto-1** (2026-09-17) is Wispr's first in-house speech model. It was "post-trained to use personal context" such as dictionary words and corrections, and it replaced the multi-recognizer ensemble (https://wisprflow.ai/canto-1-results, https://wisprflow.ai/whats-new).
- **Canto-2** (2026-11-24) is "10 times the scale of Canto-1". Wispr reports a 2.7% word error rate on its own English dictation set, against 3.7% for OpenAI GPT Transcribe and 3.4% for Gemini 3.1 Pro (self-reported). Average error across 14 languages fell from 9.9% to 6.3%. Hardest dictionary terms went from 41% to 69% correct (https://wisprflow.ai/post/introducing-canto-2, https://fourweekmba.com/ai-wispr-canto-2-posts-2-7-dictation-errors-vs-openais-3-7/). No architecture is disclosed.
- **LLM cleanup:** a **fine-tuned Llama** served on **Baseten** (TensorRT-LLM, on AWS) (https://www.baseten.co/resources/customers/wispr-flow/, https://wisprflow.ai/post/wispr-flow-creates-effortless-voice-dictation-with-llama-on-baseten). The CEO says "Llama 3.1 plus proprietary models, including some from OpenAI" (https://www.computerworld.com/article/4107331/wispr-ceo-interview-post-keyboard-office.html, 2025-12-31). An independent forensic write-up saw dictation context streamed to Baseten (https://wensenwu.com/thoughts/wispr-flow-investigation).

**Context captured** (https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness):
- Context Awareness is **on by default** on Mac and Windows. It can send "app information, on-screen text, conversation text and participants", the website domain, text before and after the cursor or selection, and on Mac the content of the focused field.
- **Screenshots are off by default.** They need Context Awareness plus a separate screen-capture switch.
- With Context Awareness off, Flow still sends the app identity and category, your name, dictionary, languages, styles and device info. Text near the cursor is then read **locally only**, to match capitalization and spacing.
- Windows needs no special permission for this. Mac needs Accessibility.
- Independent forensic review of the Mac app v1.4.752 (2026-04): a system-wide keyboard event tap, accessibility-tree reads of up to 214 elements, full textbox contents of up to 36K characters, logging of the app or URL on every switch (about 1,688 events in 30 hours), a 694 MB local SQLite with 198 MB of audio, hourly history-metadata uploads even with sharing off, and PostHog, Sentry, Segment and Datadog telemetry. Screenshot capture was not confirmed (https://wensenwu.com/thoughts/wispr-flow-investigation). No Wispr response was found.

**Privacy and data retention:**
- Current settings are "Improve the model for everyone", "Dictation cloud storage" and Local data storage (Keep, Auto-delete after 24 h, or Never store). **On desktop, model-improvement and cloud storage both start ON.** Usage metadata (word count, duration, app, timestamp) uploads even with sharing off (https://docs.wisprflow.ai/articles/9609615338-private-cloud-sync-and-data-sharing-preferences-in-wispr-flow).
- Older docs call this "Privacy Mode" and describe it as zero data retention, with subprocessors bound to the same rule (https://docs.wisprflow.ai/articles/6274675613-privacy-mode-data-retention). Notetaker transcripts are always stored in the cloud.
- Certifications claimed: SOC 2 Type II, HIPAA and ISO 27001 (https://wisprflow.ai/). Wispr was named as a customer of Delve, the compliance vendor accused in March 2026 of templated SOC 2 reports (https://techcrunch.com/2026/03/22/delve-accused-of-misleading-customers-with-fake-compliance/; the Wispr link comes via competitor Voibe, https://www.getvoibe.com/resources/is-wispr-flow-safe.md, so I haven't independently verified it). Wispr says a fresh A-LIGN SOC 2 Type I came back clean (same Voibe source, citing https://docs.wisprflow.ai/articles/3467817258-security-and-compliance-faq).
- The CEO says 25–30% of users opt in to training (https://www.computerworld.com/article/4107331/wispr-ceo-interview-post-keyboard-office.html).

**Desktop app:** Electron, per the forensic report on the Mac build (https://wensenwu.com/thoughts/wispr-flow-investigation). The Windows build is also described as Electron by competitors (https://spokenly.app/blog/wispr-flow-review), which I haven't verified. Windows requirements: Windows 10/11 **x64 only (no ARM or Snapdragon)**, 8 GB RAM recommended, about 200 MB of disk (https://docs.wisprflow.ai/articles/1036674442-supported-devices-and-system-requirements).

---

## 4. Platforms and pricing (as of 2026-12-07)

**Platforms:** Mac, Windows, iPhone and iPad (as a keyboard), and Android (as a bubble) (https://wisprflow.ai/, https://docs.wisprflow.ai/articles/2772472373-what-is-flow). Timeline: Mac first, then Windows (Product Hunt launch about a year ago, so roughly early 2025; exact date unverified), iOS in June 2025, Android 2026-02-23 (https://www.techcrunch.com/2026/02/23/wispr-flow-launches-an-android-app-for-ai-powered-dictation/).

**Pricing** (https://wisprflow.ai/pricing, https://docs.wisprflow.ai/articles/9559327591-flow-plans-and-what-s-included):

| Plan | Monthly | Annual |
|---|---|---|
| Free | $0 | $0 |
| Pro | $15/user | $144/yr ($12/mo) |
| Growth, dictation only | $23/user | $216/yr ($18/mo) |
| Growth with Notetaker | $33/user | $312/yr ($26/mo) |
| Enterprise | custom | custom |

- **Free word limit:** the pricing page now says only "Limited words per week". The exact figure "2,000/week on desktop" was **removed on 2026-11-01** (https://pricingsaas.com/news/article/wispr-flow-drops-numeric-free-plan-limits-makes-pro-meetings-unlimited). The homepage still said "2,000 words per week" when fetched today (https://wisprflow.ai/). Mobile is vaguer: a third-party report says iPhone slows after 550 words and blocks at 750 (https://www.usagepricing.com/blueprint/activity/wisprflow-2026-10-23-free-iphone-word-limit-cut; unverified against the help center). The limit resets on a fixed Sunday window. Flow slows as you approach the cap and then blocks dictation (https://docs.wisprflow.ai/articles/4760791189-free-tier-weekly-word-cap-and-bonus-words-remove-desktop-trial-experiment).
- **Trial:** 14 days of Pro, or 30 days through a referral (https://docs.wisprflow.ai/articles/9559327591-flow-plans-and-what-s-included).
- **Discounts:** students 50%, educators 40% (https://wisprflow.ai/pricing).
- Command Mode requires a paid plan or an active trial (https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode).

**Company context:** $280M Series B at a $2B valuation (2026-08-17), $361M raised in total (https://techcrunch.com/2026/08/17/wispr-raises-280m-at-2b-valuation-as-it-looks-beyond-dictation/). The CEO claims 50% month-over-month growth in 2025 and that users dictate 72% of their computer input after 5 months (https://www.computerworld.com/article/4107331/wispr-ceo-interview-post-keyboard-office.html). These are self-reported.

---

## 5. User complaints and praise

### Praise
- Speed and formatting that "feels like magic", plus seamless use across apps and with Cursor and Claude (Product Hunt Windows launch comments, https://www.producthunt.com/p/wisprflow/wispr-flow-for-windows). The thread is almost all praise, but it is a launch thread.
- Accuracy and auto-formatting in Gmail, Slack and Notion. Accessibility value for users with Parkinson's, tremors and dyslexia. Polished onboarding. Sync of dictionary and snippets across devices. iOS App Store rating of 4.8/5 (all via competitor Spokenly, https://spokenly.app/blog/wispr-flow-review; unverified).
- An HN user described it as "highest-leverage upgrade to my dev workflow" (https://news.ycombinator.com/item?id=45775874, title only).

### Complaints (what a free clone could beat)
1. **Privacy and trust.** Processing is cloud-only. Context capture and model training both default to ON on desktop. Usage metadata uploads even with sharing off. The forensic report found a keyboard event tap, per-app and URL logging, and a 694 MB local database (https://wensenwu.com/thoughts/wispr-flow-investigation; HN discussion at https://news.ycombinator.com/item?id=47781148). A 2025 screenshot-upload incident, after which the user was reportedly banned and the CTO later apologized, is reported only by competitor Voibe and is unverified (https://www.getvoibe.com/resources/is-wispr-flow-safe.md). A New York Times Magazine piece ran on 2026-08-19, surfaced on HN as "I hate Wispr Flow so much" (https://www.nytimes.com/2026/08/19/magazine/ai-dictation-app-wispr.html; paywalled, not read, so the angle is unverified).
2. **No offline mode and outage exposure.** Internet is required for every dictation. There were multi-day outages in late May to June 2026 (Voibe timeline, https://www.getvoibe.com/resources/wispr-flow-outage-june-2026/; Wispr's own changelog mentions "reliability updates describe outages" for June 4 and 17, https://wisprflow.ai/whats-new).
3. **Price.** $15/month, the free cap was cut and made vague (https://pricingsaas.com/news/article/wispr-flow-drops-numeric-free-plan-limits-makes-pro-meetings-unlimited), and Command Mode is paywalled.
4. **Windows quality and resource use.** The app reportedly idles at about 800 MB RAM and 8% CPU, and target apps like VS Code and Notepad++ have frozen. It has also been reported re-adding itself to startup against user settings. All of this comes from competitor Spokenly citing unnamed Reddit threads (https://spokenly.app/blog/wispr-flow-review), so it is **unverified; measure it yourself on camera**. Windows on ARM is not supported at all (https://docs.wisprflow.ai/articles/1036674442-supported-devices-and-system-requirements).
5. **Cleanup over-editing.** The AI sometimes rewrites what you said (Spokenly, unverified). Wispr's own docs acknowledge it with an Android article titled "Why Wispr Flow Sometimes Removes or Changes Words" (https://docs.wisprflow.ai/llms.txt) and by retiring the High and Full cleanup levels (https://docs.wisprflow.ai/articles/4283510616-auto-cleanup-control-how-much-flow-edits-your-dictation-beta).
6. **No bring-your-own-key option and no choice of model** (Spokenly analysis, https://spokenly.app/blog/wispr-flow-review). This is consistent with Wispr's docs, which never mention BYOK.
7. **Known issues listed in Wispr's own help center** include missing first words, text not pasting, breakage on non-QWERTY layouts, VPNs blocking it, and a weekly word limit that doesn't reset (https://docs.wisprflow.ai/llms.txt).
8. **Clipboard side effects.** The dictation can sit on your clipboard for up to about 7 seconds, and restored clipboard content can lose formatting (https://docs.wisprflow.ai/articles/4048537120-what-to-expect-from-flow-accuracy-and-known-limitations).

---

## 6. Open-source and free alternatives

GitHub stars and last push were pulled from the GitHub API on 2026-12-07.

| Tool | Platforms | License | Local or cloud | Stars / activity | Missing vs Wispr Flow | Windows? |
|---|---|---|---|---|---|---|
| **Handy** (https://github.com/cjpais/Handy) | Win, Mac, Linux | MIT | Fully local (Whisper, Parakeet V3, Silero VAD), plus optional LLM post-processing with a local or cloud LLM | **41.7k**, v0.10.3 released 2026-12-07 | No per-app styles, no screen/app context ("deep context"), no Command Mode on selected text, no streaming. Users note it transcribes verbatim unless post-processing is configured (https://news.ycombinator.com/item?id=49809670) | **Yes, the strongest**. Tauri/Rust app, installs via winget |
| **OpenWhispr** (https://github.com/OpenWhispr/openwhispr) | Win, Mac, Linux | MIT | Local (Whisper, Parakeet, own "Ribbon 1") or cloud via BYOK or its paid cloud (2,000 free hosted words/week) | **12.8k**, v1.12.2 released 2026-11-25 | Closest in scope: assistant hotkey that edits highlighted text, translation hotkey, meetings with diarization, dictionary. It is Electron (heavier). Per-app style auto-switching isn't documented | **Yes** |
| **FluidVoice** (https://github.com/altic-dev/FluidVoice) | Mac (Windows beta, Linux early beta) | GPL-3.0 (Mac app) | Local ASR plus a local cleanup LLM | 13.5k, active | The Windows build is a beta and is it unclear whether it's open source | Beta only |
| **VoiceInk** (https://github.com/Beingpax/VoiceInk) | Mac only | GPL-3.0 | Local | 7.3k, active | Mac only. Has per-app "Power Modes", screen context and a dictionary. Paid license for prebuilt binaries | No |
| **FreeFlow** (https://github.com/zachlatta/freeflow) | Mac only | MIT | Cloud via the user's Groq key (OpenAI-compatible) | 3.2k, active. HN Show HN 2026-02 got 277 points (https://news.ycombinator.com/item?id=47040375) | Mac only. Has deep context (a window screenshot sent to an LLM), Edit Mode, vocabulary | No |
| **Hex** (https://github.com/kitlangton/Hex, archived; successor https://github.com/anomalyco/hex) | Mac, cross-platform rewrite in progress | MIT | Local (Parakeet) | 2.9k (archived repo) | Minimal by design | Not yet |
| **Whispering / Epicenter** (https://github.com/EpicenterHQ/epicenter) | Win, Mac, Linux | AGPL-3.0 | Local or the user's own server or API | 4.9k (monorepo) | Basic dictation; HN user: "gotten a lot better on Windows despite being extremely rough" (https://news.ycombinator.com/item?id=47040375) | Yes |
| **Voquill** (https://github.com/voquill/voquill) | Win, Mac, Linux, mobile | AGPL-3.0 | Local Whisper or BYOK cloud | 1.0k, active | Has writing styles, dictionary, AI cleanup and an assistant, so it's feature-close. Small community | Yes |
| **Superwhisper** (https://superwhisper.com) | Mac, Windows (since Dec 2025), iOS | Proprietary, paid | Local plus cloud | — | Pro about $8.49/mo, about $85/yr or $249.99 lifetime (third-party figures, unverified: https://alternativeto.net/news/2025/12/ai-powered-transcription-tool-superwhisper-has-officially-launched-a-windows-version). The Windows build is reported to be behind the Mac one | Yes, paid |
| **Spokenly** (https://spokenly.app/pricing) | Mac, Win, Linux, iOS, Android | Proprietary (free tier) | Free local Whisper/Parakeet plus BYOK; Pro $12/mo for hosted models and cleanup | — | Free cleanup needs your own LLM key | Yes |
| **MacWhisper** (https://www.macwhisper.com/) | Mac (and iOS) | Proprietary; Pro €64 one-time | Local plus BYOK | — | Mac only | No |
| **Windows Voice Typing (Win+H)** | Windows 10/11 | Built in | Reported to be cloud; unverified (https://iamtypist.dev/blog/windows-voice-typing) | — | Auto-punctuation only; no dictionary, styles or LLM rewrite | Built in |
| **Windows Voice Access "Fluid dictation"** (https://support.microsoft.com/accessibility/windows/voice-access/fluid-dictation) | Windows 11 **Copilot+ PCs only**, English only | Built in | On-device small language models | — | Fixes grammar, punctuation and filler words, and "Undo that" reverts. Hardware-locked; no dictionary, styles or snippets | Copilot+ only |

Smaller Windows-specific repos (all under 500 stars): SpeakoFlow (MIT, Win/Mac/Linux, https://github.com/AbhishekBarali/SpeakoFlow), Yap (MIT, https://github.com/AkuchiS/Yap), OpenFlow (GPL, Windows, https://github.com/LuiInventions/OpenFlow), Sotto (MIT, Windows with OpenVINO, https://github.com/smirk-dev/sotto).

**Takeaways for positioning:** Handy already owns "free, local, cross-platform" with 41.7k stars. OpenWhispr owns "open-source Wispr plus Granola". The open gap on **Windows** is the *Wispr-like AI layer done well and lightweight*: app-aware styles, context from nearby text, Command Mode on selected text and Backtrack. Today you get it either in a heavy Electron app (OpenWhispr) or only on Mac (FreeFlow, VoiceInk). An HN maker noted the tradeoff: a local LLM post-pass pushed total latency to 5–10 s, though Handy's maintainer said under 3 s was achievable (https://news.ycombinator.com/item?id=47040375).

---

## 7. Recommended feature list for a clone

The ranking is my judgment, weighted by what Wispr makes default or paid, what reviewers praise, and what HN users ask for. It has **not been validated with ytgap or user data** and is a hypothesis.

### MVP (Windows first)
1. **Global hold-to-talk hotkey (default Ctrl+Win) plus a toggle hands-free mode (Ctrl+Win+Space, and double-tap).** This is the core loop. Copy Wispr's defaults so switchers feel at home.
2. **Paste at the cursor in any app through the clipboard, restoring the user's clipboard afterwards**, with the Shift+Insert fallback for VS Code, Cursor and terminals. Add a "Paste last transcript" hotkey (Shift+Alt+Z) for failed inserts.
3. **Fast, accurate ASR with a local default** (Parakeet V3 or Whisper turbo on CPU/GPU) and an optional cloud option (Groq or OpenAI BYOK). Offline and free is the headline advantage over Wispr.
4. **LLM cleanup pass**: remove filler words, add punctuation and lists, handle Backtrack ("actually…", "scratch that"). Offer None, Light and Medium levels like Wispr. Use BYOK cloud by default for speed, with an optional local small model.
5. **Floating mini bar** with live level bars while listening, a processing state, and Esc to cancel. Start and stop sounds that can be turned off.
6. **Personal dictionary and replacements**, fed to both the ASR prompt and the LLM.
7. **History** (local only) with copy and retry. Retry matters because Wispr users lose audio on failures.
8. **Privacy by design**: no account, no telemetry, everything stored locally, open source. This is the line to put on camera.
9. **Lightweight footprint.** A Tauri or native app rather than Electron, with idle RAM measured and shown on screen against Wispr's reported (unverified) 800 MB.

### v2
1. **Command Mode**: hold a hotkey to rewrite the selected text by voice ("make this shorter"), or with nothing selected, draft at the cursor. Wispr paywalls this.
2. **App-aware styles**: detect the foreground process (Slack or Discord means casual, Outlook means email/formal, an IDE means code mode) with per-app overrides.
3. **Context from nearby text**: read the focused field and surrounding text through Windows UI Automation to fix name spellings. Make it opt-in and local-first.
4. **Snippets** (spoken trigger expands to saved text).
5. **Developer mode**: recognise file names and identifiers, and @file tagging for Cursor and Claude Code prompts. This fits Kevin's audience. Wispr's "Prompt Engineer" transform (ramble turned into a structured prompt) is also worth copying.
6. **Transforms**: hotkey-bound custom prompts run on the selection.
7. **Multilingual** auto-detect and a translate-on-dictate hotkey.
8. **Mouse-button triggers** (Mouse 4/5, middle click).
9. **Streaming preview** of partial text in the bar. HN users ask for this and Wispr doesn't do it.
10. Later or out of scope: a meeting notetaker (it would be its own project), mobile apps, sync.
