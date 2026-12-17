#!/usr/bin/env python3
"""Merge upstream without resetting the fork; conflicts leave main untouched."""
import datetime
import json
import os
import subprocess
import sys

UPSTREAM = "https://github.com/Kheopsian/Hydranos.git"
ANCHOR = datetime.date(2026, 12, 2)


def due(day, event):
    return event == "workflow_dispatch" or (day - ANCHOR).days % 3 == 0


PREFIX = "sync/conflict-"
REF = "refs/remotes/upstream/main"


class MergeConflict(RuntimeError):
    def __init__(self, files):
        super().__init__("Conflit de fusion, main reste inchangée.")
        self.files = files


def api(path, *args):
    return json.loads(subprocess.check_output(
        ["gh", "api", f"repos/Aerya/Hydranos/{path}", *args], text=True))


def notify(sha, files):
    # Leave an in-progress resolution alone, even if upstream has moved.
    pulls = api("pulls?state=open&base=main&per_page=100", "--paginate", "--slurp")
    for page in pulls:
        for pr in page:
            if (pr["head"]["label"].startswith("Aerya:" + PREFIX)
                    and pr["user"]["login"] == "github-actions[bot]"):
                return pr["html_url"]

    branch = PREFIX + sha[:12]
    ref = "refs/heads/" + branch
    # The upstream commit already belongs to this fork network. Never update
    # an existing ref: it may contain a maintainer's unpublished resolution.
    existing = subprocess.check_output(["git", "ls-remote", "origin", ref], text=True)
    if not existing:
        api("git/refs", "-f", "ref=" + ref, "-f", "sha=" + sha)
    elif existing.split()[0] != sha:
        raise RuntimeError("La branche de résolution a été modifiée, intervention requise.")

    run = "https://github.com/Aerya/Hydranos/actions/runs/" + os.environ["GITHUB_RUN_ID"]
    paths = "\n".join("    " + ascii(name)[:400] for name in files[:100])
    if len(files) > 100:
        paths += "\n    …"
    body = (
        f"@Aerya La synchronisation avec Kheopsian/Hydranos est bloquée au commit `{sha}`. "
        "La branche `main` du fork reste inchangée.\n\n"
        f"**Fichiers en conflit ({len(files)})**\n\n{paths}\n\n"
        f"Fusionner `main` dans `{branch}`, résoudre les conflits et vérifier les tests "
        "avant de sortir cette PR du mode brouillon.\n\n"
        f"[Voir l’exécution du workflow]({run})"
    )
    return api("pulls", "-f", "base=main", "-f", "head=" + branch, "-F", "draft=true",
               "-f", "title=Résoudre les conflits de synchronisation avec Kheopsian/Hydranos",
               "-f", "body=" + body)["html_url"]


def merge(ref):
    if subprocess.run(["git", "merge-base", "--is-ancestor", ref, "HEAD"], check=False).returncode == 0:
        return False
    result = subprocess.run(["git", "merge", "--no-ff", "--no-edit", "-m",
                             "Synchroniser les changements du dépôt d’origine", ref], check=False)
    if result.returncode:
        try:
            files = subprocess.check_output(
                ["git", "diff", "--name-only", "--diff-filter=U", "-z"]
            ).decode(errors="replace").split("\0")[:-1]
        finally:
            if subprocess.run(["git", "rev-parse", "-q", "--verify", "MERGE_HEAD"],
                              stdout=subprocess.DEVNULL).returncode == 0:
                subprocess.run(["git", "merge", "--abort"], check=True)
        if files:
            raise MergeConflict(files)
        result.check_returncode()
    return True


def main():
    if sys.argv[1:] == ["due"]:
        today = datetime.datetime.now(datetime.timezone.utc).date()
        print("due=" + str(due(today, os.environ.get("EVENT_NAME", "schedule"))).lower())
    elif sys.argv[1:] == ["merge"]:
        subprocess.run(["git", "fetch", "--no-tags", UPSTREAM,
                        "refs/heads/main:refs/remotes/upstream/main"], check=True)
        try:
            changed = merge(REF)
        except MergeConflict as conflict:
            sha = subprocess.check_output(["git", "rev-parse", REF], text=True).strip()
            url = notify(sha, conflict.files)
            with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
                summary.write(f"Conflit de synchronisation. [Ouvrir la PR]({url})\n")
            raise SystemExit(f"::error::Conflit de synchronisation. PR en attente {url}")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            output.write("changed=" + str(changed).lower() + "\n")
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
            summary.write("Fusion préparée pour validation.\n" if changed else "Le fork contient déjà tous les changements de l’amont.\n")
    else:
        raise SystemExit("usage: sync_upstream.py due|merge")


if __name__ == "__main__":
    main()
