#!/usr/bin/env python3
"""Builds the scripted arch3d user guide into pages and the list of gaps.

    python3 tools/guide/build_guide.py --out DIR [--only a,b,c] [--no-render] [--sections PATH]

See docs/arch3d/guide/README.md ("Building the pages"). Standard library only.
Only the keys it reads matter here; the section key `rules` and the step keys `same`, `prompt`,
`keepPointer` and `quiet` belong to the guide test and are ignored.
"""
import argparse
import html
import json
import os
import re
import subprocess
import sys

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
DEFAULT_SECTIONS = os.path.join(ROOT, "docs", "arch3d", "guide", "sections")
TEST_CMD = [
    "cargo", "test", "-q", "-p", "cadcraft-ui-egui", "--test", "guide_sections",
    "--", "every_guide_section_follows_the_rules_and_replays_clean", "--exact",
]

CSS = """body{font-family:sans-serif;max-width:50em;margin:2em auto;padding:0 1em;line-height:1.5;color:#222}
img{max-width:100%;border:1px solid #ccc}
blockquote{margin:.5em 0;padding:.3em 1em;border-left:4px solid #c80;background:#fff6e5}
code{background:#eee;padding:0 .2em}
section{margin-top:3em}"""


def load_sections(sections_dir):
    """Returns [(name, section dict)] in folder order."""
    out = []
    for name in sorted(os.listdir(sections_dir)):
        path = os.path.join(sections_dir, name, "section.json")
        if not os.path.isfile(path):
            continue
        with open(path, encoding="utf-8") as f:
            out.append((name, json.load(f)))
    return out


def steps_of(section):
    steps = section.get("steps")
    return [s for s in steps if isinstance(s, dict)] if isinstance(steps, list) else []


def gap_lines(section):
    """The (say, gap) of each gap step."""
    return [(str(s.get("say") or "(no text)"), str(s["gap"])) for s in steps_of(section) if s.get("gap")]


def blocks(section, pictures):
    """The section's content: ("item", n, say), ("gap", text) or ("shot", name, caption)."""
    out = []
    n = 0
    for s in steps_of(section):
        if s.get("setup"):
            continue
        if s.get("say"):
            n += 1
            out.append(("item", n, str(s["say"])))
            if s.get("gap"):
                out.append(("gap", str(s["gap"])))
        if s.get("shot") and pictures:
            out.append(("shot", str(s["shot"]), str(s.get("caption") or "")))
    return out


def section_md(name, section, pictures):
    lines = ["# " + str(section.get("title", name)), "", str(section.get("summary", "")), ""]
    if section.get("start"):
        lines += ["**Start:** " + str(section["start"]), ""]
    seen_item = False
    for b in blocks(section, pictures):
        pad = "   " if seen_item else ""
        if b[0] == "item":
            seen_item = True
            lines += ["%d. %s" % (b[1], b[2]), ""]
        elif b[0] == "gap":
            lines += ["   > Not in the interface yet: " + b[1], ""]
        else:
            lines += [pad + "![%s](img/%s/%s.png)" % (b[2], name, b[1]), ""]
            if b[2]:
                lines += [pad + "*" + b[2] + "*", ""]
    return "\n".join(lines).rstrip() + "\n"


def inline_html(text):
    """Escapes everything, then converts **bold** and `code`."""
    t = html.escape(text, quote=True)
    t = re.sub(r"`([^`]+)`", r"<code>\1</code>", t)
    t = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", t)
    return t


def section_html(name, section, pictures):
    out = ['<section id="%s">' % html.escape(name, quote=True),
           "<h2>%s</h2>" % html.escape(str(section.get("title", name))),
           "<p>%s</p>" % inline_html(str(section.get("summary", "")))]
    if section.get("start"):
        out.append("<p><strong>Start:</strong> %s</p>" % inline_html(str(section["start"])))
    open_list = False
    for b in blocks(section, pictures):
        if b[0] == "item":
            if open_list:
                out.append("</li>")
            else:
                out.append("<ol>")
                open_list = True
            out.append('<li value="%d">%s' % (b[1], inline_html(b[2])))
        elif b[0] == "gap":
            out.append("<blockquote>Not in the interface yet: %s</blockquote>" % inline_html(b[1]))
        else:
            src = html.escape("img/%s/%s.png" % (name, b[1]), quote=True)
            fig = '<figure><img src="%s" alt="%s">' % (src, html.escape(b[2], quote=True))
            if b[2]:
                fig += "<figcaption><em>%s</em></figcaption>" % html.escape(b[2])
            out.append(fig + "</figure>")
    if open_list:
        out.append("</li></ol>")
    out.append("</section>")
    return "\n".join(out)


def index_html(rendered, pictures):
    toc = "\n".join('<li><a href="#%s">%s</a></li>' % (html.escape(n, quote=True), html.escape(str(s.get("title", n))))
                    for n, s in rendered)
    body = "\n".join(section_html(n, s, pictures) for n, s in rendered)
    return ('<!DOCTYPE html>\n<html lang="en"><head><meta charset="utf-8">'
            "<title>The arch3d user guide</title><style>%s</style></head><body>\n"
            "<h1>The arch3d user guide</h1>\n<nav><ul>\n%s\n</ul></nav>\n%s\n</body></html>\n" % (CSS, toc, body))


def gaps_md(all_sections):
    lines = ["# Gaps", ""]
    total = 0
    for name, s in all_sections:
        gaps = gap_lines(s)
        if not gaps:
            continue
        lines += ["## " + str(s.get("title", name)), ""]
        lines += ["- %s : %s" % g for g in gaps]
        lines.append("")
        total += len(gaps)
    lines.append("Total: %d gaps" % total)
    return "\n".join(lines) + "\n"


def render(out, names):
    """Runs the guide test once per name (or once for all); returns 0 or the exit code."""
    env = dict(os.environ, CADCRAFT_GUIDE_OUT=os.path.join(out, "img"))
    for only in (names or [None]):
        e = dict(env)
        e.pop("CADCRAFT_GUIDE_ONLY", None)
        if only is not None:
            e["CADCRAFT_GUIDE_ONLY"] = only
        r = subprocess.run(TEST_CMD, cwd=ROOT, env=e, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        if r.returncode != 0:
            sys.stdout.write(r.stdout)
            return 1
    return 0


def write(path, text):
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def main(argv=None):
    p = argparse.ArgumentParser(description="Builds the scripted guide as pages and the gap list.")
    p.add_argument("--out", required=True)
    p.add_argument("--only", default="")
    p.add_argument("--no-render", action="store_true")
    p.add_argument("--sections", default=DEFAULT_SECTIONS)
    a = p.parse_args(argv)

    all_sections = load_sections(a.sections)
    known = {n for n, _ in all_sections}
    only = [x.strip() for x in a.only.split(",") if x.strip()]
    for x in only:
        if x not in known:
            print("unknown section: " + x, file=sys.stderr)
            return 2
    os.makedirs(a.out, exist_ok=True)
    pictures = not a.no_render
    if pictures:
        code = render(a.out, only)
        if code:
            return code
    rendered = [(n, s) for n, s in all_sections if not only or n in only]
    for n, s in rendered:
        write(os.path.join(a.out, n + ".md"), section_md(n, s, pictures))
    write(os.path.join(a.out, "index.html"), index_html(rendered, pictures))
    write(os.path.join(a.out, "GAPS.md"), gaps_md(all_sections))
    return 0


if __name__ == "__main__":
    sys.exit(main())
