"""Build and verify the x86-64 Linux release assets from a locked checkout."""

import argparse
import gzip
import hashlib
import json
import shutil
import subprocess
import tarfile
import tempfile
from email.utils import formatdate
from pathlib import Path

TARGET = "x86_64-unknown-linux-musl"
MAINTAINER = "The Sudoer <thesudoer2@gmail.com>"


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def dependency_notices(metadata):
    packages = {p["id"]: p for p in metadata["packages"]}
    graph = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}
    pending = [metadata["resolve"]["root"]]
    included = set()
    while pending:
        for dep in graph[pending.pop()]:
            if dep["pkg"] in included or not any(kind["kind"] is None for kind in dep["dep_kinds"]):
                continue
            included.add(dep["pkg"])
            pending.append(dep["pkg"])

    notices = []
    for package_id in sorted(included):
        package = packages[package_id]
        folder = Path(package["manifest_path"]).parent
        notices.append(f'{package["name"]} {package["version"]}\n{package["license"]}')
        for file in sorted(folder.iterdir()):
            if file.is_file() and file.name.upper().startswith(
                ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")
            ):
                notices.append(f"{file.name}\n{file.read_text(encoding='utf-8')}")
    return "\n\n".join(notices) + "\n"


def build_deb(root, archive, version, destination):
    binary = root / "usr/bin/tmind"
    binary.parent.mkdir(parents=True)
    shutil.copy2(archive / "bin/tmind", binary)
    docs = root / "usr/share/doc/tmind"
    docs.mkdir(parents=True)
    for file in archive.iterdir():
        if file.is_file():
            name = "copyright" if file.name == "LICENCE" else file.name
            shutil.copy2(file, docs / name)
    changelog = f"""tmind ({version}) unstable; urgency=medium

  * Release tmind {version}.

 -- {MAINTAINER}  {formatdate()}
"""
    (docs / "changelog.Debian.gz").write_bytes(gzip.compress(changelog.encode(), mtime=0))
    control = root / "DEBIAN"
    control.mkdir()
    size = output("du", "-sk", root / "usr").split()[0]
    (control / "control").write_text(f"""Package: tmind
Version: {version}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: {MAINTAINER}
Installed-Size: {size}
Homepage: https://github.com/thesudoer2/tmind
Description: terminal mind mapping with keyboard and mouse controls
 Create and edit maps offline with folding, search, node notes and themes.
 Export maps to SVG, Markdown, FreeMind and other formats.
""")
    files = sorted(path for path in (root / "usr").rglob("*") if path.is_file())
    sums = "".join(
        f"{hashlib.md5(path.read_bytes()).hexdigest()}  {path.relative_to(root)}\n"
        for path in files
    )
    (control / "md5sums").write_text(sums)
    subprocess.run(
        ["dpkg-deb", "--root-owner-group", "-Zxz", "--build", root, destination],
        check=True,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", help="Require a matching v-prefixed Cargo version")
    args = parser.parse_args()
    metadata = json.loads(
        output("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET)
    )
    root_id = metadata["resolve"]["root"]
    package = next(p for p in metadata["packages"] if p["id"] == root_id)
    version = package["version"]
    if args.tag and args.tag != f"v{version}":
        parser.error(f"{args.tag} does not match Cargo version {version}")
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--target", TARGET, "--bin", "tmind"],
        check=True,
    )
    target = Path(metadata["target_directory"])
    binary = target / TARGET / "release/tmind"
    assets = target / "release-assets"
    assets.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        archive = work / f"tmind-{version}-linux-x86_64"
        (archive / "bin").mkdir(parents=True)
        shutil.copy2(binary, archive / "bin/tmind").chmod(0o755)
        for name in ("LICENCE", "README.md", "config.example.toml"):
            shutil.copy2(name, archive / name)
        (archive / "THIRD-PARTY-NOTICES.txt").write_text(dependency_notices(metadata))
        rust_docs = Path(output("rustc", "--print", "sysroot")) / "share/doc/rust"
        shutil.copy2(
            rust_docs / "COPYRIGHT-library.html", archive / "RUST-LIBRARY-NOTICES.html"
        )
        deb = work / f"tmind_{version}_amd64.deb"
        tar = work / f"{archive.name}.tar.gz"
        build_deb(work / "debian", archive, version, deb)
        with tarfile.open(tar, "w:gz") as bundle:
            bundle.add(archive, arcname=archive.name)

        extracted = work / "extracted"
        extracted.mkdir()
        subprocess.run(["dpkg-deb", "-x", deb, extracted], check=True)
        subprocess.run(["tar", "-xzf", tar, "-C", extracted], check=True)
        for app in (extracted / "usr/bin/tmind", extracted / archive.name / "bin/tmind"):
            if app.read_bytes() != binary.read_bytes() or output(app, "--version") != f"tmind {version}":
                raise SystemExit(f"Failed to verify {app}")
        checksums = work / "SHA256SUMS"
        checksums.write_text("".join(
            f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n"
            for path in (deb, tar)
        ))
        for path in (deb, tar, checksums):
            shutil.copy2(path, assets / path.name)
    print(f"Release assets written to {assets}")


if __name__ == "__main__":
    main()
