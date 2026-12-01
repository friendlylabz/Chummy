# /// script
# requires-python = ">=3.14"
# dependencies = []
#
# [tool.chummy]
# name = "run_shell"
# title = "Run shell command"
# version = "1.3.1"
# network = true
# timeout = 120
# risky = true
# needs = ["programs", "direct-network"]
# ///
"""Runs a real shell command (`sh -c`) in the agent's workspace.

Unlike run_command (a small shell written in Python), this starts real
programs, so it needs a sandbox that has them: Container or OpenShell. In
the Native (WebAssembly) sandbox it's shown greyed out and never offered.

It still runs inside that sandbox: only the workspace is there, and whatever
the image has installed is what's available. In the Container sandbox, the
Persistence setting decides how long a container lives: each call gets a
fresh one (the default, with HOME in its /tmp), or a container is kept for
the run or while Chummy runs, with HOME at `.chummy-home` in the
workspace, so git settings and what's installed for the user (pip --user,
cargo install, npm -g) stay between calls. Either way, nothing a call
starts outlives it. There's no network unless the
tool's Internet switch is on (off by default). Then, in the Container
sandbox, the programs it starts get the container engine's ordinary
network: git, pip, npm and curl work, and Chummy can't check where they
connect, so they can also reach this computer and the local network.
OpenShell keeps them offline.

Potentially unsafe: the model can delete or overwrite anything in the
workspace in one command, and run code it wrote (until the time limit).
"""

import os
import re

import chummy

MAX_OUT = 30_000
TIME_LIMIT = 110

# What programs say when there's no network.
OFFLINE = re.compile(
    r"(?i)could not resolve|temporary failure in name resolution|name or service not known|"
    r"network is unreachable|no route to host|getaddrinfo|failed to establish a new connection|"
    r"could not connect|connection refused|nodename nor servname"
)


def offline_hint():
    """Why a program found no network, when the call has none."""
    how = os.environ.get("CHUMMY_NETWORK", "off")
    if how == "direct":
        return ""
    if how == "web":
        return "[no network here: only the Container sandbox gives the programs this tool starts a network]"
    return "[no network here: this tool's internet access is off]"


def cut(text):
    """Keeps the start and the end (where errors usually are), within what
    the model will see."""
    most = chummy.room(MAX_OUT)
    if len(text) <= most:
        return text
    head, tail = text[: most // 3], text[-(most * 2 // 3):]
    return f"{head}\n[… {len(text) - len(head) - len(tail):,} characters cut …]\n{tail}"


@chummy.tool
def run_shell(command: str) -> str:
    """Run a real shell command in the workspace with sh -c: any program installed in the sandbox (git, make, compilers, test runners…). Nothing outside the workspace; depending on the sandbox's settings HOME may be kept between calls, but processes it starts end with the call. No network unless the user turned on this tool's internet access; then programs like git, pip and curl can go online.

    command: the command line, like  make test  or  ls -la src | head
    """
    # Imported here: the WebAssembly Python that reads tool descriptions
    # can't start programs.
    import subprocess

    if not command.strip():
        raise chummy.ToolError("Give a command to run.")
    os.chdir(chummy.WORKSPACE)
    # In a kept container, HOME is a folder in the workspace that stays
    # between calls; what programs install for the user goes on PATH.
    home = os.environ.get("CHUMMY_HOME") or "/tmp"
    path = os.environ.get("PATH") or "/usr/local/bin:/usr/bin:/bin"
    if os.environ.get("CHUMMY_HOME"):
        path = ":".join(f"{home}/{d}" for d in (".local/bin", ".cargo/bin", ".npm-global/bin")) + ":" + path
    env = {
        "PATH": path,
        "HOME": home,
        "LANG": "C.UTF-8",
    }
    if os.environ.get("CHUMMY_HOME"):
        env["NPM_CONFIG_PREFIX"] = f"{home}/.npm-global"
    if os.environ.get("TZ"):
        env["TZ"] = os.environ["TZ"]
    try:
        p = subprocess.run(
            ["sh", "-c", command],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            env=env,
            timeout=TIME_LIMIT,
        )
    except FileNotFoundError:
        raise chummy.ToolError("This sandbox has no sh, so it can't run shell commands.")
    except subprocess.TimeoutExpired as e:
        out = (e.stdout or b"").decode("utf-8", "replace")
        text = cut(out.rstrip("\n"))
        return f"{text}\n[stopped after {TIME_LIMIT} seconds]" if text else f"[stopped after {TIME_LIMIT} seconds]"
    text = cut(p.stdout.decode("utf-8", "replace").rstrip("\n"))
    status = f"[exit code {p.returncode}]"
    hint = offline_hint() if p.returncode and OFFLINE.search(text) else ""
    if hint:
        status = f"{status}\n{hint}"
    return f"{text}\n{status}" if text else f"(no output)\n{status}"
