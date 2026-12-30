# Your privacy

[Back to the start page](../README.md)

**Your voice is turned into text on your PC, and stays there.** There is no account, no server of ours, no statistics.

## What goes online

- **Speech models**, from Hugging Face, when you ask for one. The version is pinned and the file is checked (SHA-256).
- **New versions**: shortly after it starts, then once a day, stdvox asks GitHub for the last version number. GitHub sees your IP address, as for any visit. Turn it off in Options > App.
- **Your other computers**, only if you add one: stdvox connects with your own `ssh`, every two minutes while it runs and at each dictation.
- The windows of the app use WebView2, a part of Windows. Its background traffic is turned off here, but Windows keeps it up to date.

What you send to Claude is then handled by Claude, like anything you type there.

## What is kept

- **Audio**: never written to disk.
- **Your words**: the last four texts stay in memory until you quit, even cancelled ones, so that you can find them again. They are never saved. The log holds durations, volumes, device names and errors (which may include file paths), never your words.
- **Copied texts** are kept out of the clipboard history of Windows and of its sync between devices. Another clipboard tool, or a remote desktop that shares the clipboard, may still read them.

## When the microphone is used

- While you dictate.
- While a message for Claude waits for your answer, to hear “send”, “next” or “cancel”: 30 seconds after the last change, 15 in full screen, more for a long text. Whoever speaks near the microphone is heard: a film that says “send” by itself could send your message. Use headphones, or turn this off.
- The rest of the time, nothing listens. The microphone stays open for one minute after a dictation so that the next one starts at once, and that sound is thrown away as it arrives. You can change this too.

## What stdvox looks at

- **To find your sessions**: the list Claude Code keeps in `~/.claude/sessions`, the titles of your terminals, the list of running programs, and the command lines of `ssh` and `wsl`. It never opens your conversation files.
- **Before writing to a session**: the visible screen of its terminal, in memory, to find the input box and make sure it is empty.
- **To write in the right place**: the title of the window you dictate into, and the program it belongs to.
- **To look like glass**, with the two see-through themes: the picture behind the overlay, which never leaves the app.

**Screen sharing** shows the overlay, with your text and the names of your sessions, while a message for Claude waits for your answer, and whenever an app is in full screen.

## Where things are

| | |
|---|---|
| Settings | `%APPDATA%\lol.c4t.stdvox` |
| Models, measured speeds, log, data of the windows | `%LOCALAPPDATA%\lol.c4t.stdvox` |
| *Start with Windows* | a `stdvox` value in the `Run` key of your account |
