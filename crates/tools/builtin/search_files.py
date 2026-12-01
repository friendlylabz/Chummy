# /// script
# requires-python = ">=3.14"
# dependencies = []
#
# [tool.chummy]
# name = "search_files"
# title = "Search files"
# version = "2.1.0"
# timeout = 60
# ///
"""Searches the text in the agent's workspace, like grep.

Small models often mix up plain text and regular expressions, so a search
that finds nothing tries the other reading once and says so: a pattern like
`def \\w+\\(` sent without regex=true is still searched as a regular
expression, an invalid regular expression is searched as plain text, and
grep's `\\|` and Perl's `/…/` are understood.
"""

import os
import re

import chummy

SKIP = {".git", "node_modules", "__pycache__", ".venv", "venv", ".mypy_cache", ".pytest_cache", "dist", "build", "target"}
MAX_FILE = 2_000_000
MAX_CHARS = 30_000
MAX_LINE = 300
#: Characters that only mean something in a regular expression.
META = re.compile(r"\\[dDwWsSbB]|[.][*+?]|[|^$]|\[.+\]|\(.*\)|[*+?]\??$|\{\d+(,\d*)?\}")


def _braces(pattern):
    """Expands {a,b} in a glob: *.{ts,svelte} → *.ts, *.svelte."""
    m = re.search(r"\{([^{}]*,[^{}]*)\}", pattern)
    if not m:
        return [pattern]
    out = []
    for part in m.group(1).split(","):
        out += _braces(pattern[: m.start()] + part + pattern[m.end():])
    return out


def _glob_rx(glob):
    """A glob as a regular expression: * within a name, ** across folders."""
    out, i = "", 0
    while i < len(glob):
        c = glob[i]
        if glob.startswith("**/", i):
            out, i = out + "(?:.*/)?", i + 3
        elif glob.startswith("**", i):
            out, i = out + ".*", i + 2
        elif c == "*":
            out, i = out + "[^/]*", i + 1
        elif c == "?":
            out, i = out + "[^/]", i + 1
        elif c == "[" and "]" in glob[i + 2:]:
            j = glob.index("]", i + 2)
            body = glob[i + 1 : j]
            if body.startswith("!"):
                body = "^" + body[1:]
            out, i = out + "[" + body.replace("\\", "\\\\") + "]", j + 1
        else:
            out, i = out + re.escape(c), i + 1
    return re.compile(out + r"\Z", re.IGNORECASE)


def _globs(file_glob):
    """Name filters from file_glob: several may be given, split by commas or spaces."""
    parts = [g.strip().lstrip("./") for g in re.split(r"[,\s]+(?![^{]*\})", file_glob.strip()) if g.strip()]
    out = []
    for p in parts:
        for g in _braces(p):
            out.append((("/" in g), _glob_rx(g)))
    return out


def _files(root, globs):
    if os.path.isfile(root):
        yield root
        return
    for folder, dirs, files in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in SKIP and not d.startswith("."))
        for name in sorted(files):
            full = os.path.join(folder, name)
            if globs:
                rel = os.path.relpath(full, chummy.WORKSPACE)
                if not any(rx.match(rel if has_dir else name) for has_dir, rx in globs):
                    continue
            yield full


def _read(full):
    """A file's lines, or None for binary and huge files."""
    try:
        if os.path.getsize(full) > MAX_FILE:
            return None
        with open(full, "rb") as f:
            raw = f.read()
    except OSError:
        return None
    if b"\0" in raw[:8192]:
        return None
    return raw.decode("utf-8", errors="replace").replace("\r\n", "\n").split("\n")


def _readings(pattern, regex, flags):
    """The ways to read the pattern, in order: (compiled, note when used)."""
    tries = []

    def add(text, as_regex, note):
        try:
            rx = re.compile(text if as_regex else re.escape(text), flags)
        except re.error:
            return
        if all(rx.pattern != t.pattern for t, _ in tries):
            tries.append((rx, note))

    if regex:
        body = pattern
        slashed = re.fullmatch(r"/(.+)/([a-z]*)", pattern, re.DOTALL)
        if slashed:
            body = slashed.group(1)
        try:
            re.compile(body, flags)
            add(body, True, "")
        except re.error as e:
            add(pattern, False, f"That isn't a valid regular expression ({e}), so it was searched as plain text.")
        if "\\|" in body:
            add(body.replace("\\|", "|"), True, "Read \\| as “or”, as grep does.")
        add(pattern, False, "Nothing matched as a regular expression; searched for the text as written instead.")
    else:
        add(pattern, False, "")
        if META.search(pattern):
            text = pattern.replace("\\|", "|") if "|" not in pattern.replace("\\|", "") else pattern
            add(text, True, "No line contains that exact text; searched it as a regular expression instead.")
    quoted = re.fullmatch(r"([\"'`])(.+)\1", pattern, re.DOTALL)
    if quoted:
        add(quoted.group(2), regex, "Searched without the quotes around the pattern.")
    return tries


@chummy.tool
def search_files(
    pattern: str,
    path: str = ".",
    regex: bool = False,
    file_glob: str = "",
    ignore_case: bool = True,
    context_lines: int = 0,
    max_results: int = 200,
    files_only: bool = False,
) -> str:
    """Find the lines in the workspace's text files that contain a pattern, with file names and line numbers (like grep).

    pattern: the text to look for (or a regular expression, with regex)
    path: a folder or file to search, relative to the workspace; . is everything
    regex: treat pattern as a Python regular expression, like def \\w+\\( or TODO|FIXME
    file_glob: only search files whose name matches, like *.py, *.{ts,svelte} or docs/**/*.md
    ignore_case: match upper and lower case alike
    context_lines: also show this many lines before and after each match (0 to 5)
    max_results: most matching lines to show
    files_only: list only the files that match, with how many matching lines each
    """
    if not pattern:
        raise chummy.ToolError("Give a pattern to search for.")
    root = chummy.workspace_path(path)
    if not os.path.exists(root):
        raise chummy.ToolError(f"Not found: {path}. Use find_files or list_files to see what's there.")
    globs = _globs(file_glob)
    flags = re.IGNORECASE if ignore_case else 0
    tries = _readings(pattern, regex, flags)
    if not tries:
        raise chummy.ToolError("That pattern can't be searched for.")

    ctx = min(max(0, context_lines), 5)
    limit = max(1, max_results)
    budget = chummy.room(MAX_CHARS)
    searched = 0
    for rx, note in tries:
        out = [note] if note else []
        size, hits, total, files_hit, stopped, searched = len(note), 0, 0, 0, False, 0
        for full in _files(root, globs):
            lines = _read(full)
            if lines is None:
                continue
            searched += 1
            matched = [i for i, l in enumerate(lines) if rx.search(l)]
            if not matched:
                continue
            files_hit += 1
            total += len(matched)
            if stopped:
                continue  # only counting now
            rel = os.path.relpath(full, chummy.WORKSPACE)
            if files_only:
                row = f"{rel} ({len(matched)})"
                if size + len(row) > budget:
                    stopped = True
                    continue
                out.append(row)
                size += len(row) + 1
                continue
            is_match = set(matched)
            shown = set()
            for i in matched:
                if hits >= limit or size > budget:
                    stopped = True
                    break
                hits += 1
                lo, hi = max(0, i - ctx), min(len(lines) - 1, i + ctx)
                if ctx and len(out) > bool(note) and lo not in shown and (lo - 1) not in shown:
                    out.append("--")
                for j in range(lo, hi + 1):
                    if j in shown:
                        continue
                    shown.add(j)
                    sep = ":" if j in is_match else "-"
                    text = lines[j].rstrip()
                    if len(text) > MAX_LINE:
                        text = text[:MAX_LINE] + " […]"
                    row = f"{rel}{sep}{j + 1}{sep} {text}"
                    out.append(row)
                    size += len(row) + 1
        if files_hit:
            break
    else:
        if not searched:
            where = f" matching {file_glob}" if globs else ""
            return f"No text files{where} in {path}."
        what = "regular expression" if regex else "text"
        scope = f" in {searched} files" + (f" matching {file_glob}" if globs else "")
        return f"No lines match the {what} “{pattern}”{scope}."

    if stopped and files_only:
        out.append(f"[Showed {len(out) - bool(note)} of {files_hit} matching files. Narrow the search (path, file_glob).]")
    elif stopped:
        out.append(
            f"[Showed {hits} of {total} matching lines in {files_hit} files. Narrow the search "
            "(path, file_glob, a longer pattern) or use files_only to see which files match.]"
        )
    return "\n".join(out)
