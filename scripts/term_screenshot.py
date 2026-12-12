#!/usr/bin/env python3
"""Render a command and its output as a terminal-window PNG (no desktop).

Usage:
  term_screenshot.py -o out.png [--title T] [--cols 100] [--cwd DIR] -- CMD [ARGS...]
  term_screenshot.py -o out.png --text FILE --prompt 'cmd shown after $'

Runs CMD (with FORCE_COLOR/CLICOLOR_FORCE set), turns ANSI colours into HTML
in a dark terminal frame, and screenshots just that frame with headless
chromium. Use only for commands that are safe to run; nothing is sanitised.
"""
import argparse, html, os, re, shlex, shutil, subprocess, sys, tempfile

PALETTE = ["#2e3436", "#cc0000", "#4e9a06", "#c4a000", "#3465a4", "#75507b", "#06989a", "#d3d7cf",
           "#555753", "#ef2929", "#8ae234", "#fce94f", "#729fcf", "#ad7fa8", "#34e2e2", "#eeeeec"]
SGR = re.compile(r"\x1b\[([0-9;]*)m")
OTHER = re.compile(r"\x1b\[[0-9;?]*[A-Za-ln-z]|\x1b\][^\x07]*\x07|\r")


def ansi_to_html(text):
    out, fg, bold = [], None, False
    pos = 0
    text = OTHER.sub("", text)
    for m in SGR.finditer(text):
        out.append(span(text[pos:m.start()], fg, bold))
        codes = [int(c) if c else 0 for c in m.group(1).split(";")] or [0]
        i = 0
        while i < len(codes):
            c = codes[i]
            if c == 0: fg, bold = None, False
            elif c == 1: bold = True
            elif c == 22: bold = False
            elif 30 <= c <= 37: fg = PALETTE[c - 30 + (8 if bold else 0)]
            elif 90 <= c <= 97: fg = PALETTE[c - 90 + 8]
            elif c == 39: fg = None
            elif c == 38 and i + 2 < len(codes) and codes[i + 1] == 5:
                n = codes[i + 2]; fg = PALETTE[n] if n < 16 else None; i += 2
            elif c == 38 and i + 4 < len(codes) and codes[i + 1] == 2:
                fg = "#%02x%02x%02x" % tuple(codes[i + 2:i + 5]); i += 4
            i += 1
        pos = m.end()
    out.append(span(text[pos:], fg, bold))
    return "".join(out)


def span(s, fg, bold):
    if not s: return ""
    style = (f"color:{fg};" if fg else "") + ("font-weight:bold;" if bold else "")
    return f'<span style="{style}">{html.escape(s)}</span>' if style else html.escape(s)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("-o", "--out", required=True)
    ap.add_argument("--title", default="terminal")
    ap.add_argument("--cols", type=int, default=100)
    ap.add_argument("--max-lines", type=int, default=40)
    ap.add_argument("--cwd")
    ap.add_argument("--text", help="use this file's content as output instead of running CMD")
    ap.add_argument("--prompt", help="command line to show (defaults to CMD)")
    ap.add_argument("cmd", nargs=argparse.REMAINDER)
    a = ap.parse_args()
    cmd = a.cmd[1:] if a.cmd[:1] == ["--"] else a.cmd
    if a.text:
        output = open(a.text, encoding="utf-8", errors="replace").read()
    else:
        if not cmd: ap.error("give a command after --")
        env = dict(os.environ, FORCE_COLOR="1", CLICOLOR_FORCE="1", COLUMNS=str(a.cols), TERM="xterm-256color")
        r = subprocess.run(cmd, cwd=a.cwd, env=env, capture_output=True, text=True, errors="replace")
        output = r.stdout + r.stderr
    lines = output.rstrip("\n").split("\n")
    if len(lines) > a.max_lines:
        lines = lines[:a.max_lines - 1] + ["..."]
    shown = a.prompt or " ".join(shlex.quote(c) for c in cmd)
    body = '<span style="color:#8ae234">$</span> ' + html.escape(shown) + "\n" + ansi_to_html("\n".join(lines))
    rows = len(lines) + 1
    width = int(a.cols * 8.45) + 40
    height = rows * 19 + 70
    page = f"""<!doctype html><meta charset="utf-8"><style>
html,body{{margin:0;background:transparent}}
.win{{width:{width - 16}px;margin:8px;border-radius:8px;background:#1e1e1e;box-shadow:0 2px 8px rgba(0,0,0,.4);overflow:hidden}}
.bar{{height:28px;background:#323232;display:flex;align-items:center;padding:0 10px;font:12px sans-serif;color:#bbb}}
.dot{{width:12px;height:12px;border-radius:50%;margin-right:7px}}
.t{{flex:1;text-align:center;margin-right:57px}}
pre{{margin:0;padding:12px 14px;color:#d3d7cf;font:14px/19px 'DejaVu Sans Mono',monospace;white-space:pre-wrap;word-break:break-all}}
</style><div class="win"><div class="bar"><span class="dot" style="background:#ff5f56"></span><span class="dot" style="background:#ffbd2e"></span><span class="dot" style="background:#27c93f"></span><span class="t">{html.escape(a.title)}</span></div><pre>{body}</pre></div>"""
    chromium = shutil.which("chromium") or shutil.which("chromium-browser") or shutil.which("google-chrome")
    if not chromium: sys.exit("chromium not found")
    with tempfile.TemporaryDirectory() as d:
        f = os.path.join(d, "t.html"); open(f, "w").write(page)
        png = os.path.join(d, "t.png")
        subprocess.run([chromium, "--headless=new", "--no-sandbox", "--disable-gpu", "--hide-scrollbars",
                        "--default-background-color=00000000", f"--window-size={width},{height + 200}",
                        f"--screenshot={png}", "file://" + f], capture_output=True, timeout=60)
        try:
            from PIL import Image
            im = Image.open(png); bbox = im.getbbox()
            (im.crop(bbox) if bbox else im).save(a.out)
        except ImportError:
            shutil.copy(png, a.out)
    print(a.out)


if __name__ == "__main__":
    main()
