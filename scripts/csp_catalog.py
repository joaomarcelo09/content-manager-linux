"""Rebuild the numeric CSP catalog from the same pinned ZIP as the mod installer."""
import hashlib
import re
import sys
import zipfile
from pathlib import Path

MODULES = """general smart_shadows extra_fx grass_fx lighting_fx weather_fx
graphics_adjustments particles_fx reflections_fx smart_mirror fake_shadows_fx
ffb_tweaks tyres_fx windscreen_fx brakedisc_fx neck track_adjustments gui dxgi_tweaks""".split()
DIGEST = "0729ccaebb403a7a6d1c40516990da8116cb5f56eea4c1fe0bdd29863a5a6ffb"
NUMBER = r"-?(?:\d+\.?\d*|\.\d+)"
ROOT = Path(__file__).resolve().parents[1]


def bounds(hint, default):
    if hint in ("1 or 0", "0 or 1"):
        return "0,1"
    match = re.match(rf"from ({NUMBER})(?: [^;]*?)? to ({NUMBER})(?: |,|$)", hint)
    if match:
        low, high = map(float, match.groups())
        if low < high and low <= float(default) <= high:
            step = re.search(rf"round to ({NUMBER})", hint)
            inc = step[1] if step else "1" if "round" in hint else "0"
            return f"{low}:{high}:{inc}"
    options = []
    for part in hint.split(","):
        match = re.fullmatch(r"(-?\d+) for .+", part.strip()) or re.fullmatch(r".+ is (-?\d+)", part.strip())
        if not match:
            return None
        options.append(match[1])
    if len(set(options)) == len(options) > 1 and default in options:
        return ",".join(options)


def inventory(module, text):
    section = ""
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("["):
            section = line.strip("[]")
        if line.lower() == "; hidden":
            section = ""
        if not re.fullmatch("[A-Z0-9_]+", section):
            continue
        if module == "general" and not section.startswith(("OPTIMIZATIONS", "FPS_LIMIT_TWEAKS")):
            continue
        if module == "dxgi_tweaks" and section not in ("COMMON", "BASIC"):
            continue
        if module == "ffb_tweaks" and section not in ("BASIC", "GYRO2", "TWEAKS"):
            continue
        if re.search("SCRIPT|DEV|FIREWORK|SHADER_REPLACEMENTS|PLUGIN|LUA", section):
            continue
        parts = [x.strip() for x in line.split(";")]
        if len(parts) < 3 or not parts[1] or "hidden" in parts[2:]:
            continue
        match = re.fullmatch(rf"([A-Z][A-Z_0-9]*)\s*=\s*({NUMBER})", parts[0])
        if not match:
            continue
        key, default = match.groups()
        if re.search("SCRIPT|LUA|PLUGIN|DOWNLOAD|ONLINE|NETWORK|EXPERIMENTAL|DLL|EXECUT|CUSTOM_FONT", key):
            continue
        spec = bounds(parts[2], default)
        if spec:
            yield f"{module} {section}.{key} {default} {spec}"


def main(path):
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != DIGEST:
            raise ValueError("Expected official CSP 0.2.11")
    data = []
    with zipfile.ZipFile(path) as archive:
        for module in MODULES:
            text = archive.read(f"extension/config/{module}.ini").decode("utf-8-sig")
            rows = list(inventory(module, text))
            print(module, len(rows))
            data.extend(rows)
    target = ROOT / "src-tauri/src/library/drive/settings/csp-3465.txt"
    target.write_text("\n".join(data) + "\n")
    print("Total", len(data))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
