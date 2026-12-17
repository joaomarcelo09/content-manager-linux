#!/usr/bin/env python3
"""Inspect manually selected Assetto Corsa race.ini snapshots without revealing values.

On Arch, use Steam's settings and your file manager to locate your Steam library.
Find Assetto Corsa's Proton compatibility data by its Steam app ID, 244210. In
its Windows prefix, navigate through drive_c, users, steamuser, Documents,
Assetto Corsa, and cfg to find the existing race.ini. Your setup may differ;
select the existing file yourself. Nothing is searched automatically.
If Documents is a symlink, inspect its target in your file manager's properties,
navigate to that real directory, and explicitly select race.ini there. The
selected path must use real directories throughout, without symlink components.

Run this script with one selected filename, or two selected snapshot filenames.
With one filename, --reread waits for Enter before each new read and compares
it with the previous read; any other input or end of input exits. For a useful
manual experiment, save a normal Tatuus/Monza baseline snapshot yourself, play
a changed practice selection manually through Steam, then select the two
snapshots. This tool never creates snapshots or performs game actions.

The named fields are candidate hypotheses, not verified meanings. Presence does
not imply a nonempty value. Comparison reports equality of parsed text only;
absence is reported separately, including when both snapshots lack a field.
Changes can have other causes and do not prove a launch method or G01. Outputs
contain field labels and states only, not selected filenames or field values.
Input is limited to 1 MiB of UTF-8, optionally with a BOM; CRLF is accepted.
Files and path components must not be symlinks. Malformed or duplicate INI data
is rejected, as are indented content, multiline values, and section headers
with trailing text. The utility only reads selected files and does not write files.
"""

import argparse
import configparser
import io
import os
import stat
import sys

LIMIT = 1024 * 1024
FIELDS = (("RACE", "MODEL"), ("RACE", "TRACK"), ("RACE", "CONFIG_TRACK"),
          ("CAR_0", "MODEL"), ("SESSION_0", "TYPE"))


class SafeParser(argparse.ArgumentParser):
    def error(self, message):
        self.print_usage(sys.stderr)
        self.exit(2, "Invalid arguments. Select one or two files; see --help.\n")


class InspectionError(Exception):
    pass


def read_file(path):
    descriptors = []
    try:
        parts = path.split(os.sep)
        start = os.sep if os.path.isabs(path) else "."
        directory = os.open(start, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
        descriptors.append(directory)
        parts = [part for part in parts if part]
        if not parts:
            raise InspectionError("Select an existing regular file.")
        for part in parts[:-1]:
            directory = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=directory)
            descriptors.append(directory)
        pinned = os.open(parts[-1], os.O_PATH | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=directory)
        descriptors.append(pinned)
        info = os.fstat(pinned)
        if not stat.S_ISREG(info.st_mode):
            raise InspectionError("Select an existing regular file; special files are not supported.")
        if info.st_size > LIMIT:
            raise InspectionError("File exceeds the 1 MiB limit.")
        fd = os.open(f"/proc/self/fd/{pinned}", os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC)
        descriptors.append(fd)
        opened = os.fstat(fd)
        if not stat.S_ISREG(opened.st_mode) or (info.st_dev, info.st_ino) != (opened.st_dev, opened.st_ino):
            raise InspectionError("Cannot safely open the selected file.")
        data = bytearray()
        while len(data) <= LIMIT:
            chunk = os.read(fd, min(65536, LIMIT + 1 - len(data)))
            if not chunk:
                break
            data.extend(chunk)
        if len(data) > LIMIT:
            raise InspectionError("File exceeds the 1 MiB limit.")
        after = os.fstat(fd)
        if (info.st_size, info.st_mtime_ns, info.st_ctime_ns) != (after.st_size, after.st_mtime_ns, after.st_ctime_ns):
            raise InspectionError("File changed while reading; retry with a stable snapshot.")
        return bytes(data)
    except OSError:
        raise InspectionError("Cannot safely open or read the selected file; check access, file type, and symlinks.") from None
    finally:
        for fd in reversed(descriptors):
            os.close(fd)


def parse_snapshot(data):
    try:
        content = data.decode("utf-8-sig")
        content = content.replace("\r\n", "\n")
        if any(char in content for char in "\x00\r\v\f\x1c\x1d\x1e\x85\u2028\u2029"):
            raise ValueError
        for line in content.split("\n"):
            stripped = line.strip()
            if not stripped or stripped.startswith(("#", ";")):
                continue
            if line[0].isspace():
                raise ValueError
            if line.startswith("["):
                if not stripped.endswith("]"):
                    raise ValueError
                name = stripped[1:-1]
                if not name or name != name.strip() or "[" in name or "]" in name:
                    raise ValueError
        parser = configparser.ConfigParser(interpolation=None, strict=True, empty_lines_in_values=False)
        parser.read_file(io.StringIO(content))
        if parser.defaults():
            raise ValueError
        sections = {}
        for section in parser.sections():
            name = section.upper()
            if name in sections:
                raise ValueError
            sections[name] = section
        result = {}
        for section, field in FIELDS:
            actual = sections.get(section)
            if actual is not None and parser.has_option(actual, field):
                result[(section, field)] = parser.get(actual, field, raw=True)
        return result
    except (UnicodeError, configparser.Error, ValueError):
        raise InspectionError("Invalid encoding or malformed, duplicate, or unsupported INI data; select a valid snapshot.") from None


def show(first, second=None):
    for field in FIELDS:
        label = " ".join(field)
        if second is None:
            state = "present" if field in first else "absent"
        elif field not in first and field not in second:
            state = "absent in both"
        elif field not in first:
            state = "absent in first; present in second"
        elif field not in second:
            state = "present in first; absent in second"
        elif first[field] == second[field]:
            state = "present in both; unchanged"
        else:
            state = "present in both; changed"
        print(f"{label}: {state}")


def main():
    parser = SafeParser(prog="inspect_race_ini.py", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter,
                        usage="%(prog)s [--reread] FILE [FILE]")
    parser.add_argument("--reread", action="store_true", help="With one file, compare again only after Enter.")
    parser.add_argument("files", metavar="FILE", nargs="*", help="One selected file or two selected snapshots.")
    args = parser.parse_args()
    if len(args.files) not in (1, 2) or (args.reread and len(args.files) != 1):
        parser.error("invalid selection")
    try:
        first = parse_snapshot(read_file(args.files[0]))
        if len(args.files) == 2:
            show(first, parse_snapshot(read_file(args.files[1])))
        else:
            show(first)
            while args.reread:
                try:
                    response = input("Press Enter to re-read, or type anything and Enter to exit: ")
                except EOFError:
                    break
                if response:
                    break
                second = parse_snapshot(read_file(args.files[0]))
                show(first, second)
                first = second
    except InspectionError as error:
        print(f"Inspection failed: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        print("\nInspection cancelled.", file=sys.stderr)
        return 1
    return 0


def run():
    try:
        try:
            status = main()
        except SystemExit as error:
            status = error.code
        sys.stdout.flush()
        sys.stderr.flush()
        return status
    except (Exception, KeyboardInterrupt):
        try:
            sys.stderr.write("Inspection failed: input or output error.\n")
            sys.stderr.flush()
        except Exception:
            pass
        sys.stdout = None
        sys.stderr = None
        return 1


if __name__ == "__main__":
    sys.exit(run())
