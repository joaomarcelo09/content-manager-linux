import hashlib
import json
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from pathlib import Path

PROJECT = Path("project")
BINARY = "usr/bin/cm-internal"
DESKTOP = "usr/share/applications/cm-internal.desktop"
ICON = "usr/share/icons/hicolor/128x128/apps/cm-internal.png"
PAYLOAD = {
    BINARY: PROJECT / "target/release/content-manager-linux",
    DESKTOP: Path("cm-internal.desktop"),
    ICON: PROJECT / "src-tauri/icons/icon.png",
}
METADATA = {".PKGINFO", ".MTREE", ".BUILDINFO"}
COMMANDS = [
    "get_status", "get_library", "update_setup", "get_index", "refresh_library",
    "cancel_scan", "get_preview", "preview_diagnostics", "export_diagnostics",
]
PERMISSIONS = ["allow-" + command.replace("_", "-") for command in COMMANDS]
PERMISSIONS += ["core:event:allow-listen", "core:event:allow-unlisten"]
CSP = (
    "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; "
    "connect-src 'self' ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'; "
    "frame-src 'none'; form-action 'none'"
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_capability(capability):
    capability = capability.copy()
    capability.pop("description", None)
    require(capability == {
        "identifier": "main", "windows": ["main"], "local": True,
        "permissions": PERMISSIONS,
    }, "unexpected window, origin or permission")


def policy():
    desktop = PROJECT / "src-tauri"
    config = json.loads((desktop / "tauri.conf.json").read_text())
    security = config["app"]["security"]
    require(security["capabilities"] == ["main"] and security["csp"] == CSP, "security drift")
    require(config["build"]["frontendDist"] == "../dist", "unexpected frontend")
    main = desktop / "capabilities/main.json"
    require(list(main.parent.iterdir()) == [main], "extra capability")
    check_capability(json.loads(main.read_text()))
    commands = re.findall(r'"([a-z_]+)"', (desktop / "build.rs").read_text())
    require(commands == COMMANDS, "command manifest drift")
    version = tomllib.loads((PROJECT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    require(version == json.loads((PROJECT / "package.json").read_text())["version"] == "0.1.0",
            "package version drift")
    for asset, digest in [
        (PAYLOAD[ICON], "819241d0ef775e7adc647809f8d0f4a7028aad31bb95ec835b1fca12951349ef"),
        (PROJECT / "src/circuit.svg", "ba7d1f67189c46d9f99c2c79641537a97cd8f3431cda202fcf8ab73f87b322e1"),
    ]:
        require(hashlib.sha256(asset.read_bytes()).hexdigest() == digest, "review asset origin")
    subprocess.run(["desktop-file-validate", PAYLOAD[DESKTOP]], check=True)


def frontend(root=Path(".")):
    dist = root / "dist"
    patterns = [r"index\.html", r"assets", r"assets/index-[\w-]+\.js",
                r"assets/index-[\w-]+\.css", r"assets/circuit-[\w-]+\.svg"]
    for path in dist.rglob("*"):
        require(not path.is_symlink(), "linked frontend asset")
        name = path.relative_to(dist).as_posix()
        match = next((pattern for pattern in patterns if re.fullmatch(pattern, name)), None)
        require(match, "unexpected frontend entry")
        patterns.remove(match)
        if path.suffix == ".svg":
            require(path.read_bytes() == (root / "src/circuit.svg").read_bytes(), "unexpected SVG")
    require(not patterns, "incomplete frontend")


def check_members(members):
    directories = {str(parent) for name in PAYLOAD for parent in Path(name).parents}
    seen = set()
    for member in members:
        name = member.name.removeprefix("./")
        require(name not in seen and member.uid == member.gid == 0, "duplicate or owner")
        seen.add(name)
        if member.isdir():
            require(name in directories and member.mode == 0o755, "unexpected directory")
            continue
        require(member.isreg() and name in METADATA | PAYLOAD.keys(), "unexpected package entry")
        if name in PAYLOAD:
            expected = 0o755 if name == BINARY else 0o644
            require(member.mode == expected, "unsafe payload mode")
    require(METADATA | PAYLOAD.keys() <= seen, "missing package entry")


def check_desktop(text):
    require(text.splitlines() == [
        "[Desktop Entry]", "Type=Application", "Name=Content Manager (Internal)",
        "Comment=Browse local content offline", "Exec=/usr/bin/cm-internal",
        "Icon=cm-internal", "Terminal=false", "Categories=Utility;",
    ], "desktop entry drift")


def check_info(info):
    require({"pkgname = cm-internal", "pkgver = 0.1.0-1", "arch = x86_64"} <= set(info),
            "unexpected package metadata")
    require(not any(line.startswith("license =") for line in info), "license claim")
    dependencies = {line.removeprefix("depend = ") for line in info if line.startswith("depend = ")}
    require(dependencies == {"glibc", "gcc-libs", "gtk3", "webkit2gtk-4.1", "libsoup3",
                             "hicolor-icon-theme"}, "runtime dependency drift")
    print("Runtime packages", *sorted(dependencies))


def inspect_archive(archive):
    with tarfile.open(fileobj=archive) as package_file:
        check_members(package_file.getmembers())
        for member in package_file:
            name = member.name.removeprefix("./")
            if name == ".PKGINFO":
                info = package_file.extractfile(member).read().decode().splitlines()
                check_info(info)
            if name in PAYLOAD:
                data = package_file.extractfile(member).read()
                require(data == PAYLOAD[name].read_bytes(), "payload differs from build")
                print(name, hashlib.sha256(data).hexdigest())
                if name == DESKTOP:
                    check_desktop(data.decode())
                if name == BINARY:
                    require(data[:6] == b"\x7fELF\x02\x01" and data[18:20] == b"\x3e\x00",
                            "expected x86_64 ELF")
                    binary = Path("checked/cm-internal")
                    binary.parent.mkdir(exist_ok=True)
                    binary.write_bytes(data)
                    binary.chmod(0o755)
    return binary


def package():
    policy()
    with tempfile.TemporaryFile() as archive:
        subprocess.run(["zstd", "-dc", "cm-internal-0.1.0-1-x86_64.pkg.tar.zst"],
                       stdout=archive, check=True)
        archive.seek(0)
        binary = inspect_archive(archive)
    subprocess.run(["readelf", "-h", "-d", binary], check=True)
    result = subprocess.run(["ldd", binary], stdout=subprocess.PIPE, text=True, check=True)
    print(result.stdout)
    require("not found" not in result.stdout, "missing runtime library")
    for library in ("libgtk-3.so", "libwebkit2gtk-4.1.so"):
        require(library in result.stdout, "missing " + library)


if __name__ == "__main__":
    {"policy": policy, "frontend": frontend, "package": package}[sys.argv[1]]()
