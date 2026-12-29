# Runs on the remote host through `ssh host python3 -I -`; Saywhere prepends ACTION/PID/SID/TEXT_HEX.
import glob, json, os, subprocess, sys, time

sys.stdout.reconfigure(encoding="utf-8")
SESSIONS = globals().get("SESSIONS", os.path.expanduser("~/.claude/sessions"))
TMUX = globals().get("TMUX", ["tmux"])
RULE = "──────"


def load(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def is_claude(pid):
    try:
        with open(f"/proc/{pid}/cmdline", "rb") as f:
            return b"claude" in f.read()
    except OSError:
        return False


def in_front(pid, tty):
    """Claude is the program that reads the keys of this terminal: not suspended, not behind an editor."""
    try:
        with open(f"/proc/{pid}/stat") as f:
            stat = f.read().rpartition(")")[2].split()
        return stat[0] not in "Tt" and stat[2] == stat[5] and os.readlink(f"/proc/{pid}/fd/0") == tty
    except OSError:
        return False


def tmux(*args, **options):
    return subprocess.run([*TMUX, *args], capture_output=True, text=True, timeout=5, **options)


def pane_of(s):
    return (s.get("tmux") or "").rpartition(".")[2]


def squeeze(text):
    return "".join(text.split())


def read_box(pane):
    """Content of Claude's input box and whether it is a draft, or None. Same rules as prompt.rs."""
    x, y = tmux("display-message", "-p", "-t", pane, "#{cursor_x} #{cursor_y}").stdout.split()
    lines = tmux("capture-pane", "-p", "-t", pane).stdout.split("\n")
    rules = [i for i, line in enumerate(lines) if line.lstrip().startswith(RULE)]
    if len(rules) < 2 or not lines[rules[-2] + 1].startswith("❯"):
        return None
    start = rules[-2] + 1
    text = squeeze("".join(lines[start:rules[-1]])[1:])
    return text, bool(text) and (int(x), int(y)) != (2, start)


def holds(box, text):
    if not box:
        return False
    folded = box[0].startswith("[Pastedtext#") and box[0].endswith("]") and box[0][12:-1].isdigit()
    return box[0] == squeeze(text) or (folded and len(text) > 200)


def state(s):
    """Same rule in sessions.rs."""
    status = s.get("status", "")
    return "asking" if status == "waiting" and s.get("waitingFor") == "input needed" else status


def list_sessions():
    print("OK")
    # Title that tmux gives to the terminal when this pane is the one it shows, and whether it shows it now.
    panes = {}
    for line in tmux("list-panes", "-a", "-F", "#{pane_id} #{pane_active}#{window_active} #{T:set-titles-string}").stdout.splitlines():
        pane, flags, title = (line.split(" ", 2) + ["", ""])[:3]
        panes[pane] = (flags == "11", " ".join(title.split()) if flags[:1] == "1" else "")
    for path in glob.glob(f"{SESSIONS}/*.json"):
        s = load(path)
        if s and s.get("kind") == "interactive" and pane_of(s).startswith("%") and is_claude(s["pid"]):
            name = " ".join(str(s.get("name") or os.path.basename(s.get("cwd", ""))).split())
            active = max(s.get("promptedAt") or 0, s.get("statusUpdatedAt") or 0)
            shown, title = panes.get(pane_of(s), (False, ""))
            print(s["pid"], s["sessionId"], state(s), max(0, int(time.time() * 1000 - active)), int(shown), title, name, sep="\t")
    # Without this line, the answer was cut off: a session may be missing.
    print("END")


def send():
    path = f"{SESSIONS}/{PID}.json"
    text = bytes.fromhex(TEXT_HEX).decode("utf-8")
    s = load(path)
    if not s or s.get("sessionId") != SID or not is_claude(PID):
        return "gone"
    pane = pane_of(s)
    state = tmux("display-message", "-p", "-t", pane, "#{pane_in_mode} #{pane_tty}")
    if state.returncode or not state.stdout.strip():
        return "gone"
    mode, tty = state.stdout.split()

    def ready():
        now = load(path) or {}
        return now.get("sessionId") == SID and now.get("status") in ("idle", "busy", "shell") and in_front(PID, tty)

    if mode != "0":
        tmux("send-keys", "-t", pane, "-X", "cancel")
    box = read_box(pane)
    if box and box[1]:
        return "draft"
    if not box or not ready():
        return "blocked"
    print("writing", flush=True)
    # Through stdin: arguments can be read by the other accounts of the host.
    if tmux("load-buffer", "-b", "saywhere", "-", input=text).returncode:
        return "failed"
    if tmux("paste-buffer", "-d", "-b", "saywhere", "-t", pane).returncode:
        return "typed"
    for _ in range(20):
        time.sleep(0.1)
        if holds(read_box(pane), text) and ready():
            break
    else:
        return "typed"
    if tmux("send-keys", "-t", pane, "Enter").returncode:
        return "typed"
    for _ in range(30):
        if (load(path) or {}).get("promptedAt") != s.get("promptedAt"):
            return "sent"
        if s["status"] == "busy":
            box = read_box(pane)
            if box and not box[1]:
                return "queued"
        time.sleep(0.1)
    return "unconfirmed"


def show():
    s = load(f"{SESSIONS}/{PID}.json")
    if not s or s.get("sessionId") != SID:
        return "gone"
    window = s["tmux"].rpartition(".")[0]
    if not tmux("list-clients", "-t", window.partition(":")[0]).stdout.strip():
        return "hidden"
    if tmux("select-window", "-t", window).returncode or tmux("select-pane", "-t", pane_of(s)).returncode:
        return "failed"
    return "shown\t" + tmux("display-message", "-p", "-t", pane_of(s), "#{T:set-titles-string}").stdout.strip()


if ACTION == "show":
    print(show())
elif ACTION == "list":
    list_sessions()
else:
    print(send())
