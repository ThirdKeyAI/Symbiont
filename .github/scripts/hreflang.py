#!/usr/bin/env python3
"""Point each page's hreflang alternates at that page's own translations.

The theme writes one <link rel="alternate" hreflang> per `extra.alternate`
entry, and those entries are the language home pages, so every page told
search engines that its translations were the home pages. Run this after the
English and translated builds. It links each page to the same page in every
language that has it, by absolute URL, plus x-default for the English page.
A page that exists in only one language gets no alternates.

Usage: python3 .github/scripts/hreflang.py [site_dir]
"""
import pathlib
import re
import sys
import tomllib

TAG = re.compile(r'([ \t]*)<link rel="alternate" href="[^"]*" hreflang="[^"]*">\n?')

site = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "site")
project = tomllib.loads(pathlib.Path("zensical.toml").read_text())["project"]
base = project["site_url"].rstrip("/") + "/"
# hreflang code -> directory under site/ ("" for English): {"en": "", "zh": "zh-cn", ...}
langs = {a["lang"]: a["link"].strip("/") for a in project["extra"]["alternate"]}
subdirs = {d for d in langs.values() if d}


def html_files(lang_dir):
    root = site / lang_dir if lang_dir else site
    for f in root.rglob("*.html"):
        rel = f.relative_to(root)
        if lang_dir or rel.parts[0] not in subdirs:
            yield f, rel


def url(lang, page):
    prefix = langs[lang] + "/" if langs[lang] else ""
    return base + prefix + ("" if page == "." else page + "/")


# Pages are directory URLs: site/<lang>/<page>/index.html, "." for the home page.
pages = {lang: {} for lang in langs}
for lang, d in langs.items():
    for f, rel in html_files(d):
        if f.name == "index.html" and TAG.search(f.read_text()):
            pages[lang][rel.parent.as_posix()] = f
    if "." not in pages[lang]:
        sys.exit(f"hreflang: no {lang} home page with theme alternates under {site}/{d}")

for lang, d in langs.items():
    for f, rel in html_files(d):
        html = f.read_text()
        first = TAG.search(html)
        if not first:
            continue
        page = rel.parent.as_posix() if f.name == "index.html" else None
        have = [l for l in langs if page is not None and page in pages[l]]
        alts = [(l, url(l, page)) for l in have] if len(have) > 1 else []
        if alts and "en" in have:
            alts.append(("x-default", url("en", page)))
        block = "".join(f'{first[1]}<link rel="alternate" href="{u}" hreflang="{l}">\n' for l, u in alts)
        f.write_text(html[: first.start()] + block + TAG.sub("", html[first.start() :]))
