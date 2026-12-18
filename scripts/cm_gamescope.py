#!/usr/bin/python3 -I
"""Steam launch helper for Assetto Corsa. Forward Steam's argv without a shell."""
from configparser import ConfigParser
from pathlib import Path
import os
import sys


def arguments(video, output, command):
    cfg = ConfigParser(interpolation=None, inline_comment_prefixes=(";", "#"))
    with video.open(encoding="utf-8-sig") as stream:
        cfg.read_file(stream)
    width, height = map(int, output.split("x"))
    inner = [cfg.getint("VIDEO", key) for key in ("WIDTH", "HEIGHT")]
    for w, h in (inner, (width, height)):
        if not (640 <= w <= 7680 and 480 <= h <= 4320):
            raise ValueError("Unsupported resolution")

    def option(key, choices):
        value = cfg.get("CM_LINUX", key, fallback=choices[0])
        if value not in choices:
            raise ValueError("Invalid Gamescope setting " + key)
        return value

    mode = option("WINDOW", ["fullscreen", "borderless", "windowed"])
    scaler = option("SCALER", ["stretch", "fit", "fill", "integer", "auto"])
    filtering = option("FILTER", ["linear", "nearest", "fsr", "nis"])
    refresh = cfg.getint("CM_LINUX", "REFRESH", fallback=0)
    args = ["/usr/bin/gamescope", "-w", str(inner[0]), "-h", str(inner[1])]
    if mode != "windowed":
        args += ["-W", str(width), "-H", str(height), "-f" if mode == "fullscreen" else "-b"]
    args += ["-S", scaler, "-F", filtering]
    if refresh:
        if not 30 <= refresh <= 360:
            raise ValueError("Invalid refresh rate")
        args += ["-r", str(refresh)]
    if not command:
        raise ValueError("Missing Steam command")
    return args + ["--", "env", "PROTON_LOG=1", "STEAM_COMPAT_LAUNCHER_SERVICE=proton", *command]


if __name__ == "__main__":
    prefix = Path.home() / ".local/share/Steam/steamapps/compatdata/244210/pfx"
    video = prefix / "drive_c/users/steamuser/Documents/Assetto Corsa/cfg/video.ini"
    argv = arguments(video, sys.argv[1], sys.argv[2:])
    os.execv(argv[0], argv)
