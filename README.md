# Saywhere

**Fast, private voice dictation for Windows. Your words go into the app you are using, or straight to the right Claude Code session.**

Speech is recognised on your own PC. No account, no subscription, no recording sent to a server.

![A dictation sent to a Claude Code session, then another one typed into an email](docs/images/demo.gif)

<sub>Staged with made-up sessions; the overlay is the real one.</sub>

> **Beta.** Saywhere is young and has only been tried on one PC so far, with Windows 11 and an NVIDIA card. Please tell me what breaks.

## What it does

- **Hold <kbd>Alt</kbd> + <kbd>`</kbd> and speak**: the text is typed where your cursor is, in any app. That is the key left of the 1, whatever is printed on it; you can choose others.
- **Hold <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>`</kbd> and speak** (with the single-shortcut option: tap <kbd>Alt</kbd> + <kbd>`</kbd>, then hold it). Saywhere lists your open Claude Code sessions, picks one, and shows you the text. Press `Enter` or say “send”, and it goes there. You do not need to switch windows.
- **Your keys, your way**: two shortcuts to begin with, or a single one that you press twice for Claude (Options > Dictation). You also choose the keys, and whether to hold them or press once to start and once to stop.
- **It picks the session for you**: the one in the terminal you are looking at, or else the last active one. Start with a name (“Tell the checkout page to…”) to choose another, or use the arrow keys.
- **Nothing is sent without your say-so**, and never into a session that is waiting for a permission or already holds a draft.
- **Changed your mind while speaking?** <kbd>Esc</kbd> forgets the dictation. The sound of the PC can also be lowered or muted while you speak.
- **Nothing you said is lost**: rest the mouse on the edge of the screen to see your last four texts, and click one to copy it.
- **The text is tidied up as you meant it**: “um” and “uh” are left out, “comma”, “question mark” or “new line” are written as such, and names the model gets wrong are replaced with yours. In French and English; each can be turned off.
- **It stays out of the way**: a thin line at the edge of the screen when idle. When an app is in full screen, the overlay moves to your other screen and your voice alone is enough: “send”, “next”, “cancel”.
- **Remote sessions too**: Claude Code running in tmux on another computer, over SSH.
- **English and French interface**, 14 to 100 spoken languages depending on the model.

| Soap bubble | Glass |
|---|---|
| ![The overlay with the soap bubble theme](docs/images/overlay-soap.png) | ![The overlay with the glass theme](docs/images/overlay-glass.png) |

## Install

1. Download `Saywhere_x.y.z_x64-setup.exe` from the [releases](https://github.com/Xn4m3d/saywhere/releases).
2. Run it. It installs for your account only, without administrator rights.
3. **Windows will warn you** (“Windows protected your PC”), because the installer is not signed: a certificate costs money every year. Choose *More info*, then *Run anyway*. If you would rather not, [build it yourself](#build-it-yourself).
4. On first start, Saywhere looks at your PC, suggests a model and downloads it (0.5 to 3.1 GB), then checks your microphone.

![First start: choosing a model](docs/images/first-start.png)

**You need** 64-bit Windows 10 or 11, a processor with AVX2 (most PCs since 2013) and an up-to-date graphics driver from AMD, Intel or NVIDIA (it provides Vulkan). A dedicated graphics card helps but is not required.

To uninstall, use *Installed apps* in Windows. You will be asked whether to delete the models and settings as well.

## Models

Saywhere suggests one for your PC. You can change it at any time, and use a different one when an app is in full screen, to leave the graphics card free.

| Model | Languages | Size | Wrong words per 100, English | French |
|---|---|---|---|---|
| Cohere Transcribe 2 | 14 | 2.4 GB | 3.3 | 3.7 |
| Cohere Transcribe 2 Nano | 14 | 528 MB | 4.1 | 4.9 |
| Parakeet Ultra | 25 | 740 MB | 4.3 | 4.7 |
| Whisper Turbo | 100 | 886 MB | 4.4 | 5.5 |
| GigaAM Multilingual | 21 | 828 MB | 4.5 | 4.4 |

<sub>FLEURS test set, figures from the [model cards](https://huggingface.co/handy-computer).</sub>

For a 7-second sentence, once the model is loaded: Cohere Transcribe 2 takes 0.11 s on an RTX 5070 Ti, Parakeet Ultra 0.29 s on a Ryzen 7 7800X3D without the graphics card.

![The models page of the options](docs/images/models.png)

## Privacy

- Audio is processed in memory on your PC and never written to disk. Neither is what you say: the log holds durations, volumes, device names and errors (which may include file paths), never your words.
- Saywhere goes online to download a model, from Hugging Face, when you ask for one. The version is pinned and the file is checked (SHA-256). Its windows use WebView2, a part of Windows; its background traffic is turned off here, but Windows keeps it up to date.
- Your last four texts stay in memory until you quit Saywhere, even cancelled ones, so that you can find them again. They are never saved. While an app is in full screen, the overlay can be seen by screen sharing.
- What you send to a Claude session is then handled by Claude Code, like anything you type there.
- While a message for Claude waits for your answer, the microphone is listened to and transcribed, on your PC, to hear “send”, “next” or “cancel” (for 30 seconds after the last change, 15 in full screen, up to 46 for a long text). You can turn this off.
- The rest of the time, nothing listens. The microphone stays open for one minute after a dictation so that the next one starts at once, and that sound is thrown away as it arrives. You can change this too.
- To find your sessions, Saywhere reads the list Claude Code keeps in `~/.claude/sessions` and the titles of your terminals. Before typing into a terminal, it checks that the Claude session in it is not asking for a permission. Before sending, it reads the visible screen of that terminal, in memory, to find the input box and make sure it is empty. It never opens your conversation files.
- If you add a remote computer, Saywhere connects to it with your own `ssh`, every two minutes while it runs and at each dictation.
- The overlay looks like glass because it blurs what is behind it. That picture never leaves the app.

Settings are in `%APPDATA%\lol.c4t.saywhere`, models, measured speeds, the log and the data of the windows in `%LOCALAPPDATA%\lol.c4t.saywhere`. *Start with Windows* adds a `Saywhere` value to the `Run` key of your account.

## Known limits

- Windows only for now.
- Local Claude Code sessions must run in Windows Terminal; remote ones in tmux. The Claude desktop app is not supported.
- Apps running as administrator do not accept text from Saywhere.
- No automatic updates yet: check the releases.
- Mostly tested in French. English commands were checked with synthetic voices only.

## Build it yourself

You need [Rust](https://rustup.rs) with the MSVC build tools, [Node.js](https://nodejs.org) 22.12 or later, [CMake](https://cmake.org) and the [Vulkan SDK](https://vulkan.lunarg.com) (with `VULKAN_SDK` set).

```sh
npm ci
node scripts/release.mjs
```

The installer lands in `src-tauri/target/release/bundle/nsis`. For checks, from `src-tauri`: `cargo test` and `cargo clippy --all-targets -- -D warnings`. After changing dependencies, run `node scripts/notices.mjs`.

Made with [Tauri](https://tauri.app), [Vue](https://vuejs.org) and [transcribe.cpp](https://crates.io/crates/transcribe-cpp).

## License

[MIT](LICENSE). Components and speech models keep their own licences, listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

Saywhere is an independent project, not affiliated with or endorsed by Anthropic. Claude is a trademark of Anthropic.
