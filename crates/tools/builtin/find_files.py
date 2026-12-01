# /// script
# requires-python = ">=3.14"
# dependencies = []
#
# [tool.chummy]
# name = "find_files"
# title = "Find files"
# version = "1.1.0"
# timeout = 60
# ///
"""Finds files in the agent's workspace by name pattern."""

import os
import re

import chummy

SKIP = {".git", "node_modules", "__pycache__", ".venv", "venv", ".mypy_cache", ".pytest_cache", "dist", "build", "target"}
LIMIT = 1000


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
    return re.compile(out + r"\Z")


@chummy.tool
def find_files(pattern: str, path: str = ".") -> str:
    """Find files by name pattern, like *.py, report*.md, *.{ts,svelte} or src/**/*.ts. Newest first.

    pattern: a name pattern; * matches anything in a name, ** any folders, {a,b} either. Without a /, it looks in every folder.
    path: the folder to look in, relative to the workspace
    """
    if not pattern.strip():
        raise chummy.ToolError("Give a pattern, like *.py.")
    p = pattern.strip().replace("\\", "/").removeprefix("./")
    if p.startswith("/") or ".." in p.split("/"):
        raise chummy.ToolError("Use a pattern inside the workspace, like docs/*.md.")
    root = chummy.workspace_path(path)
    if not os.path.isdir(root):
        raise chummy.ToolError(f"Folder not found: {path}")
    globs = []
    for g in _braces(p):
        # Without a folder, match the name in any folder.
        globs.append(_glob_rx(g if "/" in g else "**/" + g))
    found = []
    for folder, dirs, files in os.walk(root):
        dirs[:] = [d for d in dirs if d not in SKIP]
        for name in files:
            full = os.path.join(folder, name)
            rel = os.path.relpath(full, root).replace(os.sep, "/")
            if any(rx.match(rel) for rx in globs):
                try:
                    found.append((os.stat(full).st_mtime, os.path.relpath(full, chummy.WORKSPACE)))
                except OSError:
                    continue
    if not found:
        hint = "" if any(c in p for c in "*?[{") else f" (to match part of a name, use *{p}*)"
        return f"No files match {pattern}{hint}."
    found.sort(reverse=True)
    budget = chummy.room(60_000)
    out, size = [], 0
    for _, name in found[:LIMIT]:
        if size + len(name) + 1 > budget:
            break
        out.append(name)
        size += len(name) + 1
    if len(out) < len(found):
        out.append(f"[… and {len(found) - len(out)} more. Use a narrower pattern or path.]")
    return "\n".join(out)
