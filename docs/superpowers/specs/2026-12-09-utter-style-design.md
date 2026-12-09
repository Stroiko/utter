# Style page design

Modeled on Wispr Flow's Styles (see `docs/research/wispr-flow-product.md`, "Flow Styles"), with our own wording.

## What it does

The tone of pasted text is chosen per kind of app:

| Kind of app | How it's detected |
|---|---|
| Personal messages | WhatsApp, Telegram, Discord, Signal, Messenger, Phone Link (process name), or those sites in a browser tab |
| Work messages | Slack, Teams, Zoom, Mattermost, Webex, or Slack / Teams / Google Chat in a browser tab |
| Email | Outlook (classic and new), Thunderbird, Mailbird, eM Client, Superhuman, Spark, Postbox, or Gmail / Outlook / Yahoo / Proton / Fastmail in a browser tab |
| Other | everything else |

Browser tabs are matched on the window title: one `" - "` or `"|"` part must be exactly the site name
(an unread count like `(3) ` is dropped), so "Slack tips - YouTube" stays Other.

Tones (rule-based, so they work with AI cleanup off and in any language):

- **Formal** (default everywhere): the transcript as is.
- **Casual**: no full stop at the end.
- **Very casual** (personal only, like Wispr): no capitals and no full stop at the end. Acronyms,
  mixed-case words (iPhone) and dictionary words keep their capitals.
- **Excited**: the final full stop becomes an exclamation mark.

An ellipsis at the end is never touched.

## Where it runs

`pipeline::Dictation` takes an optional `Styler`, run after smart formatting (the cleanup model) and
just before the paste, so history and correction watching see exactly what was pasted. Terminals are
never styled, same as smart formatting. Retry (re-transcribe saved audio) is not styled. Settings are one JSON row (`styles`) in the settings table; unreadable or invalid values fall
back to Formal.

## Later

A tone could also steer the cleanup model (word choice, greetings), which needs training data for it. Per-app
overrides (move an app to another kind) if people ask.
