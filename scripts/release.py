#!/usr/bin/env python3
"""Build, verify and optionally publish a tmind release."""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "target/release-assets"
NOTES = ASSETS / "RELEASE_NOTES.md"
VERSION_FILES = ("Cargo.toml", "Cargo.lock", "README.md")
VERSION = re.compile(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}")


def run(*args, cwd=ROOT):
    print("+", *args, flush=True)
    subprocess.run(args, cwd=cwd, check=True)


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def cargo_version():
    metadata = json.loads(
        output("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1")
    )
    return next(pkg["version"] for pkg in metadata["packages"] if pkg["name"] == "tmind")


def version_number(version):
    return tuple(map(int, version.split(".")))


def bump_version(old, new):
    # Match the package name as well as the version so dependencies that
    # happen to share the same version keep their existing lockfile entries.
    before = f'name = "tmind"\nversion = "{old}"'
    after = f'name = "tmind"\nversion = "{new}"'
    changes = {}
    for filename in VERSION_FILES:
        path = ROOT / filename
        text = path.read_text(encoding="utf-8")
        if filename == "README.md":
            updated = text.replace(f"tmind_{old}_amd64.deb", f"tmind_{new}_amd64.deb")
            updated = updated.replace(f"tmind-{old}-linux-x86_64", f"tmind-{new}-linux-x86_64")
            updated = updated.replace(f"scripts/release.py {old}", f"scripts/release.py {new}")
        else:
            if text.count(before) != 1:
                raise SystemExit(f"Could not identify the tmind package in {filename}")
            updated = text.replace(before, after)
        changes[path] = updated
    for path, text in changes.items():
        path.write_text(text, encoding="utf-8")


def check_and_package(tag):
    run("cargo", "fmt", "--check")
    run("cargo", "clippy", "--locked", "--all-targets", "--all-features", "--", "-D", "warnings")
    run("cargo", "test", "--locked", "--all-features")
    run(
        "cargo", "llvm-cov", "--locked", "--all-features", "--summary-only",
        "--fail-under-lines", "90", "--fail-under-regions", "90",
    )
    run(sys.executable, "scripts/package-linux.py", "--tag", tag)
    verify_assets(tag)


def asset_names(tag):
    version = tag[1:]
    return (f"tmind_{version}_amd64.deb", f"tmind-{version}-linux-x86_64.tar.gz", "SHA256SUMS")


def verify_assets(tag):
    # Old versions can coexist in release-assets. Check the exact files the
    # publisher will upload, even if a stale SHA256SUMS passes on its own.
    deb, archive, sums = asset_names(tag)
    entries = (ASSETS / sums).read_text().splitlines()
    if sorted(line.split("  ", 1)[-1] for line in entries) != sorted([deb, archive]):
        raise ValueError(f"{sums} must cover both {tag} packages")
    run("sha256sum", "--check", "--strict", sums, cwd=ASSETS)


def github_repository():
    remote = output("git", "remote", "get-url", "origin")
    match = re.fullmatch(
        r"(?:https://github\.com/|git@github\.com:|ssh://git@github\.com/)([\w.-]+/[\w.-]+)",
        remote.removesuffix(".git"),
    )
    if not match:
        raise ValueError("Expected a GitHub origin for publishing")
    return match[1]


def remote_tags():
    refs = output("git", "ls-remote", "--refs", "--tags", "origin", "refs/tags/v*")
    tags = {}
    for line in refs.splitlines():
        oid, ref = line.split()
        tags[ref.removeprefix("refs/tags/")] = oid
    return tags


def previous_tag(tag, remote, published):
    # A tag on another branch or a deleted release tag left locally is not
    # a valid starting point for the public comparison.
    tags = output(
        "git", "tag", "--merged", "HEAD", "--sort=-version:refname",
        "--format=%(refname:short) %(objectname)", "v*",
    )
    for line in tags.splitlines():
        name, oid = line.split()
        if not VERSION.fullmatch(name[1:]):
            continue
        if remote is not None and remote.get(name) != oid:
            continue
        if published is not None and name not in published:
            continue
        if version_number(name[1:]) < version_number(tag[1:]):
            return name
    return None


def write_notes(tag, repo, remote=None, *, publishing=False):
    published = None
    if publishing:
        releases = github_api(repo, "releases?per_page=100")
        published = {entry["tag_name"] for entry in releases if not entry["draft"]}
    previous = previous_tag(tag, remote, published)
    revision = f"{previous}..HEAD" if previous else "HEAD"
    changes = output("git", "log", "--reverse", "--format=- %s (%h)", revision)
    notes = f"## Changes in {tag}\n\n{changes}\n"
    if previous:
        stats = output("git", "diff", "--stat", previous, "HEAD")
        notes += (
            f"\n<details>\n<summary>Changed files</summary>\n\n```text\n{stats}\n```\n\n</details>\n"
            f"\n**Full Changelog**: https://github.com/{repo}/compare/{previous}...{tag}\n"
        )
    NOTES.write_text(notes, encoding="utf-8")
    print(f"Release notes written to {NOTES}")


def github_api(repo, path):
    with urlopen(f"https://api.github.com/repos/{repo}/{path}", timeout=20) as response:
        return json.load(response)


def published_release(repo, tag):
    try:
        return github_api(repo, f"releases/tags/{tag}")
    except HTTPError as error:
        if error.code == 404:
            return None
        raise


def verify_release(release, tag):
    uploaded = {
        asset["name"] for asset in release["assets"]
        if asset["size"] > 0 and asset["state"] == "uploaded"
    }
    missing = set(asset_names(tag)) - uploaded
    if missing:
        raise ValueError(f"{tag} is missing release assets: {', '.join(sorted(missing))}")
    if release["draft"] or (release.get("body") or "").strip() != NOTES.read_text().strip():
        raise ValueError(f"{tag} needs a published release with the generated notes")
    print(f"Verified published release: {release['html_url']}")


def upload_release(repo, tag):
    # Both the local script and the tag workflow use this exact upload list.
    # If the script already published, the later CI job verifies that release.
    release = published_release(repo, tag)
    if release is None:
        run(
            "gh", "release", "create", tag, "--repo", repo, "--verify-tag",
            "--title", f"tmind {tag}", "--notes-file", NOTES, *asset_names(tag), cwd=ASSETS,
        )
        # Use the authenticated API after creation to avoid a cached 404.
        release = json.loads(output("gh", "api", f"repos/{repo}/releases/tags/{tag}"))
    verify_release(release, tag)


def wait_for_workflow(repo, tag):
    print(f"Waiting for GitHub Actions to publish {tag}...", flush=True)
    commit = output("git", "rev-parse", "HEAD")
    deadline = time.monotonic() + 1200
    while time.monotonic() < deadline:
        runs = github_api(repo, f"actions/workflows/ci.yml/runs?event=push&head_sha={commit}")
        for job in runs["workflow_runs"]:
            if job["head_branch"] != tag or job["status"] != "completed":
                continue
            release = published_release(repo, tag)
            if release is None:
                raise ValueError(f"GitHub Actions finished without publishing {tag}: {job['html_url']}")
            verify_release(release, tag)
            return
        time.sleep(30)
    raise ValueError(f"Timed out waiting for {tag} at https://github.com/{repo}/actions")


def publish(tag, repo, remote, direct, replace_local_tag):
    ref = f"refs/tags/{tag}"
    if replace_local_tag:
        run("git", "tag", "-f", "-a", tag, "-m", f"tmind {tag}")
    elif not output("git", "tag", "--list", tag):
        run("git", "tag", "-a", tag, "-m", f"tmind {tag}")
    if tag not in remote:
        run("git", "push", "--atomic", "origin", "HEAD:refs/heads/master", f"{ref}:{ref}")
    if direct:
        upload_release(repo, tag)
    else:
        wait_for_workflow(repo, tag)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", nargs="?", help="New X.Y.Z version (default: current Cargo version)")
    parser.add_argument(
        "--publish", action="store_true",
        help="Push master and the tag, then publish the verified Linux packages and notes",
    )
    parser.add_argument(
        "--replace-local-tag", action="store_true",
        help="With --publish, move an unpublished local tag for the current version to HEAD",
    )
    parser.add_argument("--from-ci", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.replace_local_tag and not args.publish:
        parser.error("--replace-local-tag requires --publish")
    current = cargo_version()
    if args.from_ci:
        tag = os.environ.get("GITHUB_REF_NAME")
        repo = os.environ.get("GITHUB_REPOSITORY")
        if args.publish or args.version or not repo or tag != f"v{current}":
            parser.error("Expected a matching GitHub Actions release tag")
        verify_assets(tag)
        write_notes(tag, repo, publishing=True)
        upload_release(repo, tag)
        return
    version = args.version or current
    if not VERSION.fullmatch(version):
        parser.error("expected a version in X.Y.Z format")
    if version_number(version) < version_number(current):
        parser.error(f"{version} is older than {current}")
    tag = f"v{version}"
    if output("git", "status", "--porcelain", "--untracked-files=no"):
        parser.error("commit tracked changes before preparing a release")
    repo = "thesudoer2/tmind"
    remote = None
    direct = False
    if args.publish:
        if output("git", "branch", "--show-current") != "master":
            parser.error("publish from the master branch")
        repo = github_repository()
        remote = remote_tags()
        local_tag = output("git", "tag", "--list", tag)
        if args.replace_local_tag and (not local_tag or tag in remote or version != current):
            parser.error("--replace-local-tag requires a local-only tag for the current version")
        if local_tag:
            ref = f"refs/tags/{tag}"
            target = output("git", "rev-parse", f"{ref}^{{commit}}")
            stale = version != current or target != output("git", "rev-parse", "HEAD")
            if stale and not args.replace_local_tag:
                message = f"Local tag {tag} points to a different commit."
                if tag not in remote and version == current:
                    message += " Use --replace-local-tag to move it to HEAD."
                parser.error(message)
            if args.replace_local_tag and not stale:
                parser.error(f"Local tag {tag} already points to HEAD")
            if tag in remote and output("git", "rev-parse", ref) != remote[tag]:
                parser.error(f"Remote tag {tag} differs from the local tag")
        elif tag in remote:
            parser.error(f"{tag} already exists on origin")
        if published_release(repo, tag):
            parser.error(f"{tag} is already published")
        if shutil.which("gh"):
            auth = subprocess.run(
                ["gh", "auth", "status", "--hostname", "github.com"],
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            )
            direct = auth.returncode == 0

    run("cargo", "llvm-cov", "--version")
    if version != current:
        bump_version(current, version)
    try:
        check_and_package(tag)
    except (OSError, ValueError, subprocess.CalledProcessError, KeyboardInterrupt):
        if version != current:
            bump_version(version, current)
        raise
    if version != current:
        run(
            "git", "commit", "-m", f"Bump tmind to {version} and update release instructions",
            "--", *VERSION_FILES,
        )
    write_notes(tag, repo, remote, publishing=args.publish)
    if args.publish:
        publish(tag, repo, remote, direct, args.replace_local_tag)
    else:
        print(f"Prepared {tag} locally. Use --publish to publish the release.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"Release failed: {error}")
