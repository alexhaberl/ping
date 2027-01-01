"""Exercise the Linux release GUI with 2,000 loopback hosts under Xvfb."""

import csv
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile


# The 1280 x 800 window at 1x scale shows all seven symbols in the summary,
# including the dimmed states. Each reference pixel covers a 2 x 2 block.
STATES = ("DOWN", "UP", "DEGRADED", "UNRESOLVED", "PENDING", "PAUSED", "STALE")
LEFT = (14, 100, 183, 296, 421, 520, 613)
SYMBOLS = """
###### .####. ...#.. ###### .####. ###.## .####.
###### ###### ..##.. #.#..# #....# ###.## #.##.#
###### ###### ..###. #....# #....# ###.## #.##.#
###### ###### .####. #....# #....# ###.## #..#.#
###### ###### .##### #....# #....# ###.## #....#
###### .####. ###### ###### .####. ###.## .####.
""".strip().splitlines()


def check_summary(path, theme):
    with path.open("rb") as image:
        if [image.readline() for _ in range(3)] != [b"P6\n", b"1280 800\n", b"255\n"]:
            raise ValueError(f"{path}: expected a 1280 x 800 PPM at 1x scale")
        pixels = image.read()
    if len(pixels) != 1280 * 800 * 3:
        raise ValueError(f"{path}: incomplete screenshot")

    def gray(x, y):
        i = (1280 * y + x) * 3
        r, g, b = pixels[i:i + 3]
        return (299 * r + 587 * g + 114 * b) // 1000

    background = gray(0, 65)
    if (theme == "light" and background < 220) or (theme == "dark" and background > 60):
        raise ValueError(f"{path}: unexpected {theme} background")
    for i, (state, left) in enumerate(zip(STATES, LEFT)):
        # Normalize the ink threshold for bright and dimmed symbols. Check the
        # contrast first so an invisible symbol cannot pass by normalization.
        ink = [[abs(gray(left + x, y) - background) for x in range(12)]
               for y in range(60, 72)]
        contrast = max(map(max, ink))
        if contrast < 36:
            raise ValueError(f"{path}: {state} has too little grayscale contrast")
        errors = 0
        for y, line in enumerate(SYMBOLS):
            for x, expected in enumerate(line.split()[i]):
                count = sum(ink[2 * y + dy][2 * x + dx] * 2 >= contrast
                            for dy in (0, 1) for dx in (0, 1))
                errors += (count >= 2) != (expected == "#")
        # Allow antialiasing differences at the edges of the glyphs.
        if errors > 2:
            raise ValueError(f"{path}: {state} differs in {errors} grayscale blocks")
    print(f"{theme}: seven distinct state symbols in grayscale")


def run(binary, theme, home, output):
    targets = [f"127.0.{i // 256}.{i % 256}" for i in range(1, 2001)]
    hosts = home / "hosts.csv"
    hosts.write_text("\n".join(targets) + "\n")
    config = home / "config" / "pingtool"
    config.mkdir(parents=True)
    (config / "settings.toml").write_text(f'[ui]\ntheme = "{theme}"\n')
    env = dict(os.environ, HOME=home, XDG_CONFIG_HOME=config.parent,
               XDG_DATA_HOME=home / "data", XDG_RUNTIME_DIR=home,
               LIBGL_ALWAYS_SOFTWARE="1", WINIT_X11_SCALE_FACTOR="1")
    env.pop("WAYLAND_DISPLAY", None)
    image = home / "window.ppm"
    command = ["xvfb-run", "-a", "-s", "-screen 0 1440x900x24", binary,
               "--hosts", hosts, "--sort", "rtt", "--quit-after", "20",
               "--screenshot", image]
    log = output / f"{theme}.log"
    try:
        with log.open("w") as stream:
            subprocess.run(command, env=env, stderr=stream, timeout=60, check=True)
    except subprocess.SubprocessError:
        print(log.read_text(), file=sys.stderr)
        raise
    text = re.sub(r"\x1b\[[0-9;]*m", "", log.read_text())
    timings = [line for line in text.splitlines() if "UI frame timing" in line]
    for line in timings:
        print(theme, line, flush=True)
    report = next((line for line in text.splitlines() if "pingtool stops" in line), None)
    if report is None:
        print(text, file=sys.stderr)
        raise ValueError(f"{log}: missing GUI timing report")
    print(theme, report, flush=True)
    fields = dict(re.findall(r"(\w+)=([\d.]+)", report))
    if len(timings) != max(1, int(fields["over_8ms"])):
        raise ValueError(f"{theme}: inconsistent number of frame timings")
    for line in timings:
        number = re.search(r"\bframe=(\d+)\b", line)
        if not number or not 1 <= int(number[1]) <= int(fields["frames"]):
            raise ValueError(f"{theme}: frame number outside the reported range")
    saved = output / f"{theme}.ppm"
    shutil.copyfile(image, saved)
    check_summary(saved, theme)
    states = {}
    for path in sorted((home / "data" / "pingtool").glob("events-*.csv")):
        with path.open(newline="") as events:
            for event in csv.DictReader(events):
                states[event["target"]] = event["to"]
    up = {host for host, state in states.items() if state == "UP"}
    if int(fields["frames"]) < 20 or int(fields["snapshots"]) < 20:
        raise ValueError(f"{theme}: too few frames or snapshots")
    if up != set(targets):
        missing = [host for host in targets if host not in up]
        raise ValueError(f"{theme}: {len(up)} hosts UP, first missing targets: {missing[:10]}")
    print(f"{theme}: {len(up)} hosts UP")
    if float(fields["max_ms"]) >= 8 or int(fields["over_8ms"]):
        raise ValueError(f"{theme}: UI frame time reached 8 ms")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Usage: python3 tests/gui/monitor.py PINGTOOL OUTPUT_DIR")
    directory = Path(sys.argv[2]).resolve()
    directory.mkdir(parents=True, exist_ok=True)
    for mode in ("light", "dark"):
        with tempfile.TemporaryDirectory() as work:
            run(Path(sys.argv[1]).resolve(), mode, Path(work), directory)
