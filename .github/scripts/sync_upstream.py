#!/usr/bin/env python3
"""Merge upstream without resetting the fork; conflicts leave main untouched."""
import datetime
import os
import subprocess
import sys

UPSTREAM = "https://github.com/Kheopsian/Hydranos.git"
ANCHOR = datetime.date(2026, 12, 2)


def due(day, event):
    return event == "workflow_dispatch" or (day - ANCHOR).days % 3 == 0


def merge(ref):
    if subprocess.run(["git", "merge-base", "--is-ancestor", ref, "HEAD"], check=False).returncode == 0:
        return False
    result = subprocess.run(["git", "merge", "--no-ff", "--no-edit", "-m",
                             "Synchroniser les changements du dépôt d’origine", ref], check=False)
    if result.returncode:
        subprocess.run(["git", "merge", "--abort"], check=True)
        raise RuntimeError("Conflit de fusion : main est inchangée. Résolution manuelle nécessaire.")
    return True


def main():
    if sys.argv[1:] == ["due"]:
        today = datetime.datetime.now(datetime.timezone.utc).date()
        print("due=" + str(due(today, os.environ.get("EVENT_NAME", "schedule"))).lower())
    elif sys.argv[1:] == ["merge"]:
        subprocess.run(["git", "fetch", "--no-tags", UPSTREAM,
                        "refs/heads/main:refs/remotes/upstream/main"], check=True)
        changed = merge("refs/remotes/upstream/main")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            output.write("changed=" + str(changed).lower() + "\n")
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
            summary.write("Fusion préparée pour validation.\n" if changed else "Le fork contient déjà tous les changements de l’amont.\n")
    else:
        raise SystemExit("usage: sync_upstream.py due|merge")


if __name__ == "__main__":
    main()
