# /// script
# requires-python = ">=3.14"
# dependencies = ["beautifulsoup4==4.15.0"]
#
# [tool.chummy]
# name = "fetch_page"
# title = "Fetch web page"
# version = "1.1.0"
# network = true
# timeout = 60
# ///
"""Fetches a web page and returns its readable text."""

from bs4 import BeautifulSoup

import chummy


TEXT_KINDS = ("text/", "json", "xml", "javascript", "yaml", "csv", "markdown")


@chummy.tool
def fetch_page(url: str, max_chars: int = 20000, start: int = 0) -> str:
    """Get the readable text of a web page, a part at a time.

    url: the full address, starting with https://
    max_chars: the most characters to return (fewer if they wouldn't fit)
    start: the character to start at; to read on, use the start the result gives
    """
    url = url.strip()
    if not url.startswith(("http://", "https://")):
        url = "https://" + url
    r = chummy.http.get(url).raise_for_status()
    kind = r.headers.get("content-type", "").lower()
    if kind and not any(k in kind for k in TEXT_KINDS):
        raise chummy.ToolError(f"{r.url} isn't a web page or text (it's {kind.split(';')[0]}), so there's nothing to read.")
    if "html" not in kind:
        text = r.text
    else:
        soup = BeautifulSoup(r.text, "html.parser")
        title = soup.title.get_text(strip=True) if soup.title else ""
        # The title is said once, at the top.
        for tag in soup(["title", "script", "style", "noscript", "svg", "nav", "footer", "header", "form"]):
            tag.decompose()
        lines = [l.strip() for l in soup.get_text("\n").splitlines()]
        body = "\n".join(l for l in lines if l)
        text = f"{title}\n\n{body}" if title else body
    total = len(text)
    begin = min(max(0, start), total)
    if begin and begin == total:
        raise chummy.ToolError(f"The page has only {total:,} characters, so there's nothing at {start:,}.")
    most = min(max(500, max_chars), chummy.room(100_000))
    part = text[begin : begin + most]
    end = begin + len(part)
    if begin == 0 and end == total:
        return f"{r.url}\n\n{part}"
    more = f"To read on, call fetch_page again with start={end}." if end < total else "That's the end of the page."
    return (
        f"{r.url} (characters {begin:,}–{end:,} of {total:,}. {more})\n\n{part}"
        + (f"\n[End of this part. {more}]" if end < total else "")
    )
