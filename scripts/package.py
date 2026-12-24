#!/usr/bin/env python3
"""Put a release build into an archive that starts by a double click.

    package.py TARGET_TRIPLE OUTPUT_FOLDER

Expects `cargo build --release --target TARGET_TRIPLE -p kepler-view -p kepler-cli` to have run."""
import pathlib
import shutil
import subprocess
import sys
import tarfile
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
README = """KEPLER {version}
Four lands that live without you, remember what happened, and can tell you why.

Start:   {start}
Needs:   a graphics card with {graphics}, about 4 GB of its memory, 6 GB of RAM.
Worlds, settings, pictures and crash notes are kept in
         {home}

The help is in the game (H). A crash leaves crash.txt in the folder above.
kepler-cli reads the same worlds from a command line: kepler-cli --help
What is simulated and what is only drawn: STATUS.md. Licences: LICENCES.txt and assets/CREDITS.md.
{note}"""


def main():
    target, out = sys.argv[1], pathlib.Path(sys.argv[2])
    windows = "windows" in target
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    name = f"kepler-{version}-{'windows' if windows else 'linux'}"
    folder = out / name
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir(parents=True)
    built = ROOT / "target" / target / "release"
    end = ".exe" if windows else ""
    shutil.copy2(built / f"kepler-view{end}", folder / f"kepler{end}")
    shutil.copy2(built / f"kepler-cli{end}", folder / f"kepler-cli{end}")
    shutil.copytree(ROOT / "crates/kepler-view/assets", folder / "assets")
    shutil.copy2(ROOT / "STATUS.md", folder)
    subprocess.check_call([sys.executable, ROOT / "scripts/licences.py", target, folder / "LICENCES.txt"])
    (folder / "README.txt").write_text(README.format(
        version=version,
        start="kepler.exe" if windows else "./kepler",
        graphics="DirectX 12 or Vulkan" if windows else "Vulkan",
        home="%APPDATA%\\KEPLER" if windows else "~/.local/share/kepler",
        note="Windows may warn that it does not know the publisher: the program is not signed.\n" if windows else "",
    ), encoding="utf-8")
    if windows:
        archive = shutil.make_archive(str(out / name), "zip", out, name)
    else:
        archive = str(out / f"{name}.tar.gz")
        with tarfile.open(archive, "w:gz", compresslevel=6) as tar:
            tar.add(folder, name)
    print(archive)


if __name__ == "__main__":
    main()
