#!/usr/bin/env python3
"""Prepare a tmind release locally and optionally trigger GitHub Actions."""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSION_FILES = ("Cargo.toml", "Cargo.lock", "README.md")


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
    run("sha256sum", "--check", "SHA256SUMS", cwd=ROOT / "target/release-assets")


def publish(tag):
    ref = f"refs/tags/{tag}"
    if output("git", "tag", "--list", tag):
        if output("git", "rev-parse", f"{ref}^{{commit}}") != output("git", "rev-parse", "HEAD"):
            raise SystemExit(f"Local tag {tag} points to a different commit")
    else:
        run("git", "tag", "-a", tag, "-m", f"tmind {tag}")
    # The existing workflow publishes the packages after the tagged build passes.
    run("git", "push", "--atomic", "origin", "HEAD:refs/heads/master", f"{ref}:{ref}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", nargs="?", help="New X.Y.Z version (default: current Cargo version)")
    parser.add_argument("--publish", action="store_true", help="Push master and the release tag to origin")
    args = parser.parse_args()
    current = cargo_version()
    version = args.version or current
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version):
        parser.error("expected a version in X.Y.Z format")
    if tuple(map(int, version.split("."))) < tuple(map(int, current.split("."))):
        parser.error(f"{version} is older than {current}")
    tag = f"v{version}"
    if output("git", "status", "--porcelain", "--untracked-files=no"):
        parser.error("commit tracked changes before preparing a release")
    if args.publish:
        if output("git", "branch", "--show-current") != "master":
            parser.error("publish from the master branch")
        if output("git", "ls-remote", "--tags", "origin", f"refs/tags/{tag}"):
            parser.error(f"{tag} already exists on origin")

    run("cargo", "llvm-cov", "--version")
    if version != current:
        bump_version(current, version)
    try:
        check_and_package(tag)
    except (OSError, subprocess.CalledProcessError, KeyboardInterrupt):
        if version != current:
            bump_version(version, current)
        raise
    if version != current:
        run(
            "git", "commit", "-m", f"Bump tmind to {version} and update release instructions",
            "--", *VERSION_FILES,
        )
    if args.publish:
        publish(tag)
    else:
        print(f"Prepared {tag} locally. Use --publish to push the release tag.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"Release failed: {error}")
