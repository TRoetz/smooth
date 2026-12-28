#!/usr/bin/env python3
"""Cut a release: tag the current commit, push the tag, and start the
release workflow, which builds smooth.exe and publishes the GitHub release.

Usage: python scripts/release.py 0.7.1

The workflow also runs on tag pushes; dispatching it by hand covers the
case where a push does not start it. The token comes from the GitHub
credential manager, the same place `git push` takes it.
"""
import json
import re
import subprocess
import sys
import urllib.error
import urllib.request


def run(*args, check=True):
    print("$", " ".join(args))
    return subprocess.run(args, check=check, capture_output=True, text=True)


def token():
    out = subprocess.run(
        ["git", "credential", "fill"],
        input="protocol=https\nhost=github.com\n",
        capture_output=True, text=True,
    ).stdout
    for line in out.splitlines():
        if line.startswith("password="):
            return line.split("=", 1)[1]
    raise SystemExit("No GitHub token in the credential manager; push once with git first.")


def main():
    if len(sys.argv) != 2 or not re.fullmatch(r"\d+\.\d+\.\d+", sys.argv[1]):
        raise SystemExit("Usage: python scripts/release.py <major.minor.patch>")
    version = sys.argv[1]
    tag = f"v{version}"

    cargo = open("Cargo.toml", encoding="utf-8").read()
    if f'version = "{version}"' not in cargo:
        raise SystemExit(f"Cargo.toml does not say version {version}; bump it first.")
    if f"## {version}" not in open("CHANGELOG.md", encoding="utf-8").read():
        raise SystemExit(f"CHANGELOG.md has no ## {version} section; add the notes first.")

    dirty = run("git", "diff", "--quiet", check=False).returncode != 0
    staged = run("git", "diff", "--cached", "--quiet", check=False).returncode != 0
    if dirty or staged:
        raise SystemExit("Uncommitted changes; commit them first.")

    if run("git", "tag", "--list", tag, check=False).stdout.strip():
        print(f"Tag {tag} already exists; reusing it.")
    else:
        run("git", "tag", "-a", tag, "-m", f"Smooth {version}")
    run("git", "push", "origin", tag)

    req = urllib.request.Request(
        "https://api.github.com/repos/TRoetz/smooth/actions/workflows/release.yml/dispatches",
        data=json.dumps({"ref": "main", "inputs": {"tag": tag}}).encode(),
        method="POST",
        headers={
            "Authorization": f"Bearer {token()}",
            "Accept": "application/vnd.github+json",
        },
    )
    try:
        urllib.request.urlopen(req)
    except urllib.error.HTTPError as e:
        raise SystemExit(f"Dispatch failed: {e.code} {e.read().decode()[:200]}")
    print(f"Release workflow started for {tag}. Follow it at https://github.com/TRoetz/smooth/actions")


if __name__ == "__main__":
    main()
