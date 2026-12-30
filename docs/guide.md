# How to use Saywhere

[Back to the start page](../README.md)

## Dictate into any app

Put your cursor where you want to write. Hold <kbd>Alt</kbd> + <kbd>`</kbd>, speak, let go. The text is typed there.

<kbd>Esc</kbd> while you speak forgets the dictation.

## Talk to Claude

1. Tap <kbd>Alt</kbd> + <kbd>`</kbd> once, then hold it and speak.
2. Your open sessions appear, with one already chosen, and your text beside them.
3. Press <kbd>Enter</kbd> or say “send”.

To choose another session, use <kbd>↑</kbd> <kbd>↓</kbd>, click it, say “next”, or start your sentence with its name: “Tell the checkout page to…”.

Saywhere chooses the session of the terminal you are looking at, or else the last active one. It does not send to a session that is waiting for a permission or that already holds a draft.

A very long text is shortened on screen: the number of hidden characters is shown in the middle.

**Take care when you dictate into a terminal yourself.** Saywhere holds back when it sees a Claude session asking for a permission there. It cannot see those that run in WSL, or on a computer you have not added: a dictated “1” would be typed, and could answer yes.

**The Claude desktop app** is in the list when it is installed. Your text is placed in a new conversation, and you send it from there. Options > Claude lets you open a new Claude Code session instead, or leave the app out. To write in the conversation that is already open, click in it and dictate as in any app.

**Sessions on another computer** must run in tmux. Add the computer in Options > Claude. It needs Python 3 and an SSH key, and you must have connected to it once from a terminal.

## Find a text again

Rest the mouse on the line at the edge of the screen: your sessions and your last four texts appear. Click a text to copy it, or a session to go to its window.

Two quick presses on the shortcut bring back a message for Claude that you did not send.

## Say the punctuation

“Comma”, “full stop”, “question mark”, “new line”, “new paragraph”, “open quote”… are written as marks, in English and French. “Um”, “uh” and small words said twice are left out. Both can be turned off in Options > Dictation.

In a terminal, a new line becomes a space, so that nothing runs before you have read it. Saywhere does not recognise the terminals inside editors, unless Claude Code runs there: a new line is Enter in them.

For a name the model gets wrong, or a long text you want behind a short word, add it to *Your own words*.

## In full screen

When an app fills a screen, the overlay moves to the other one and your voice does the rest: “send”, “next”, “cancel”. You can choose a lighter model for that moment, to leave the graphics card to the other app. With a single screen there is nowhere to show it: you can dictate into the app itself, and Saywhere asks you to leave it before a message goes to Claude.

## Apps running as administrator

Windows forbids an ordinary program to write into them. Saywhere does not ask for more rights: it copies your text, and you press <kbd>Ctrl</kbd> + <kbd>V</kbd>. Over such an app, press the shortcut once to start and once more to finish.

## Change the keys

Options > Dictation: the keys, one shortcut or two, hold or press, the words that send and cancel. To open the options, click the Saywhere icon near the clock.

## Models

Saywhere suggests one for your PC. You can change it at any time.

| Model | Languages | Size | Wrong words per 100, English | French |
|---|---|---|---|---|
| Cohere Transcribe 2 | 14 | 2.4 GB | 3.3 | 3.7 |
| Cohere Transcribe 2 Nano | 14 | 528 MB | 4.1 | 4.9 |
| Parakeet Ultra | 25 | 740 MB | 4.3 | 4.7 |
| Whisper Turbo | 100 | 886 MB | 4.4 | 5.5 |
| GigaAM Multilingual | 21 | 828 MB | 4.5 | 4.4 |

<sub>FLEURS test set, figures from the [model cards](https://huggingface.co/handy-computer).</sub>

For a 7-second sentence, once the model is loaded: Cohere Transcribe 2 takes 0.11 s on an RTX 5070 Ti, Parakeet Ultra 0.29 s on a Ryzen 7 7800X3D without the graphics card.

![The models page of the options](images/models.png)

## Updates

Saywhere looks for a new version once a day and tells you. Nothing is installed without your click, in Options > App. Each update is signed, and Saywhere refuses one that is not.

## Why does Windows warn me?

The installer does not carry a paid certificate, so Windows cannot tell who made it. If you would rather not trust it, you can [build it yourself](building.md).

## Uninstall

Use *Installed apps* in Windows. You will be asked whether to delete the models and settings as well.
