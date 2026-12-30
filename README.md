<div align="center">

<h1>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/stdvox-on-dark.svg">
  <img src="docs/images/stdvox-on-light.svg" width="360" alt="stdvox">
</picture>
</h1>

**Your voice is standard input.**

Hold a key, speak, let go: your words are written where your cursor is,<br>or handed to the right Claude session.

<a href="https://github.com/Xn4m3d/stdvox/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/download-on-dark.png"><img src="docs/images/download-on-light.png" height="56" alt="Download for Windows"></picture></a>

Free. No account. Your voice never leaves your PC.

[How to use it](docs/guide.md) &nbsp;·&nbsp; [Your privacy](docs/privacy.md)

<br>

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero-still.webp">
  <img src="docs/images/hero.webp" width="820" alt="A sentence dictated into an email, then a request dictated to a Claude Code session">
</picture>

</div>

## One shortcut, that's all

| Write anywhere | Talk to Claude | Changed your mind? |
|:---:|:---:|:---:|
| Hold <kbd>Alt</kbd> + <kbd>`</kbd>, speak, let go. | Tap it once, then hold and speak.<br>Read your text, say “send”. | Press <kbd>Esc</kbd>,<br>or say “cancel”. |

<sub><kbd>`</kbd> is the key left of the <kbd>1</kbd>, whatever is printed on it. You can pick another one.</sub>

## Watching something? Stay there

When a film, a game or a presentation fills one screen, stdvox shows up on the other one. Your voice is enough.

<div align="center">
<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/fullscreen-still.webp">
  <img src="docs/images/fullscreen.webp" width="820" alt="A film plays in full screen on one screen while a request is dictated and sent on the other">
</picture>
</div>

## Small things that help

- **It drops the “um”s** and writes the commas, question marks and new lines you say.
- **It finds the right Claude**: the session you are looking at, the last one you used, or the one you name.
- **Nothing leaves without your say-so.** A message for Claude is shown first, and waits for your “send”.
- **Nothing gets lost.** Your last four texts wait at the edge of the screen: click one to copy it.
- **It learns your words**: a name it gets wrong is a name you can teach it.
- **It stays out of sight**, a thin line at the edge of the screen until you need it.

## Pick its look

<div align="center">
<table>
<tr>
<td><picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/theme-wave-still.webp">
  <img src="docs/images/theme-wave.webp" width="400" alt="Chevron wave: sheets of paper that open like a sound wave, and a bubble that points at the chosen session">
</picture></td>
<td><picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/theme-pixel-still.webp">
  <img src="docs/images/theme-pixel.webp" width="400" alt="Pixel: a dark retro panel with a thick light frame, drawn in big square pixels">
</picture></td>
</tr>
<tr>
<td align="center"><b>Chevron wave</b></td>
<td align="center"><b>Pixel</b></td>
</tr>
<tr>
<td><picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/theme-soap-still.webp">
  <img src="docs/images/theme-soap.webp" width="400" alt="Soap bubble: a see-through panel with coloured reflections on its edges">
</picture></td>
<td><picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/theme-glass-still.webp">
  <img src="docs/images/theme-glass.webp" width="400" alt="Glass: a clear, tinted panel that lets the picture behind show through">
</picture></td>
</tr>
<tr>
<td align="center"><b>Soap bubble</b></td>
<td align="center"><b>Glass</b></td>
</tr>
</table>
</div>

## Install it in three steps

1. [Download stdvox](https://github.com/Xn4m3d/stdvox/releases/latest) (the file ending in `setup.exe`) and open it.
2. Windows says it does not know this app: choose **More info**, then **Run anyway**. <sub>[Why?](docs/guide.md#why-does-windows-warn-me)</sub>
3. stdvox picks a speech model that suits your PC, checks your microphone, and you can talk.

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/first-start-dark.png">
  <img src="docs/images/first-start.png" width="560" alt="First start: stdvox suggests a speech model that suits this PC">
</picture>
</div>

> **This is a beta.** It was built and tried on a single Windows 11 PC, mostly in French. If something breaks, [tell me](https://github.com/Xn4m3d/stdvox/issues).

## Good to know

<details>
<summary><b>What do I need?</b></summary>
<br>

64-bit Windows 10 or 11, a processor from 2013 or later (with AVX2), and 0.5 to 2.4 GB of disk per speech model. A graphics card makes it faster; it works without one.

</details>

<details>
<summary><b>Which languages?</b></summary>
<br>

You can speak 14 to 100 languages, depending on the model. The app itself is in English and French, and so are the “um”s and the punctuation you say.

</details>

<details>
<summary><b>Where are my Claude sessions found?</b></summary>
<br>

- Claude Code in Windows Terminal, on this PC.
- Claude Code in tmux on another computer, over SSH.
- The Claude desktop app: your text waits in a new conversation, and you send it there.

Claude is not required: dictation works in any app without it.

</details>

<details>
<summary><b>Does anything go online?</b></summary>
<br>

Your voice, never. stdvox downloads the speech models you ask for, and asks GitHub now and then whether there is a new version; you can turn that off. More in [Your privacy](docs/privacy.md).

</details>

<details>
<summary><b>What does not work yet?</b></summary>
<br>

- Windows does not let stdvox write into an app that runs as administrator. Your text is copied for you: press <kbd>Ctrl</kbd> + <kbd>V</kbd>.
- There is no Mac or Linux version.

</details>

---

[Full guide](docs/guide.md) · [Privacy](docs/privacy.md) · [Build it yourself](docs/building.md) · [MIT license](LICENSE) · [Components and models](THIRD-PARTY-NOTICES.txt)

<sub>Pictures are staged with made-up sessions; the overlay is the real one. stdvox is an independent project, not affiliated with or endorsed by Anthropic. Claude is a trademark of Anthropic.</sub>
