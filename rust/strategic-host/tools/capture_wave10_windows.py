"""Capture native game frames rendered into the Windows WARP texture."""
from argparse import ArgumentParser
import os
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
import time

from PIL import Image, ImageChops

from capture_z7_pages import Observer, write


def validate_png(path, viewport):
    with Image.open(path) as png:
        if png.format != "PNG" or png.size != viewport:
            raise RuntimeError(f"{path.name}: expected a PNG at {viewport}")
        red, green, blue, alpha = png.convert("RGBA").split()
        if all(lo == hi for lo, hi in (channel.getextrema() for channel in (red, green, blue))):
            raise RuntimeError(f"{path.name}: monochrome capture")
        brightness = ImageChops.lighter(ImageChops.lighter(red, green), blue)
        lit = brightness.point(lambda value: 255 if value > 8 else 0)
        visible = alpha.point(lambda value: 255 if value else 0)
        fraction = ImageChops.multiply(lit, visible).histogram()[255] / (png.width * png.height)
        if fraction < 0.01:
            raise RuntimeError(f"{path.name}: only {fraction:.2%} non-black visible pixels")
        return fraction


def capture_game(host, output):
    def status(timeout=90):
        # The live host ignores any request present when it reads its startup
        # state. Keep polling with fresh IDs until the event loop answers.
        return host.ask("status", timeout=timeout, refresh=True)["state"]

    def wait_for(label, ready, timeout=90):
        deadline = time.monotonic() + timeout
        state = None
        while (remaining := deadline - time.monotonic()) > 0:
            try:
                state = status(remaining)
            except TimeoutError as error:
                raise TimeoutError(f"{label}: native renderer did not reply to status") from error
            if ready(state):
                return state
            time.sleep(min(0.25, max(0, deadline - time.monotonic())))
        raise TimeoutError(f"{label}: {state['lobby']}, {state['feedback']}")

    def key(value):
        host.ask("key", value=value, timeout=90)

    def click(x, y):
        host.ask("click", x=x, y=y, timeout=90)

    def capture(label):
        reply = host.ask("capture", label=label, timeout=120)
        state = reply["state"]
        png = output / f"{label}.png"
        if not state["gameplay_ready"]:
            raise RuntimeError(f"{label}: native gameplay is not ready")
        write(output / f"{label}.json", reply)
        fraction = validate_png(png, tuple(state["viewport"]))
        print(f"Captured {png.name} on {state['gpu']}, {fraction:.2%} non-black pixels", flush=True)

    # Use the same French country selection and prologue as the normal window observer.
    state = wait_for("main menu", lambda s: s["lobby"] and s["lobby"]["ready"], timeout=420)
    print(f"Native offscreen renderer initialized on {state['gpu']}", flush=True)
    key("Enter")
    state = wait_for("country selection", lambda s: s["lobby"]["selection_ready"])
    width, height = state["viewport"]
    click(width / 2, height / 2)
    state = wait_for("country directory", lambda s: s["lobby"]["globe_center"] <= 0.391)
    host.ask("focus", lon=2.3522, lat=48.8566, mpp=1500, value="north", timeout=90)
    click(width * state["lobby"]["globe_center"], height / 2)
    state = wait_for("opening profile", lambda s: s["lobby"]["opening_stage"] == "Profile")
    time.sleep(1)
    host.ask("focus", lon=2.3522, lat=48.8566, mpp=1100, value="north", timeout=90)
    click(width * state["lobby"]["globe_center"], height / 2)
    state = status()
    if not state["lobby"]["birthplace"] and state["lobby"]["birthplace_drawer"]:
        click(width * 930 / 1280, height * 352 / 720)
    wait_for("registered birthplace", lambda s: s["lobby"]["birthplace"])
    key("Enter")
    deadline = time.monotonic() + 180
    while not (state := status())["gameplay_ready"]:
        if time.monotonic() >= deadline:
            raise TimeoutError(f"normal game world: {state['lobby']}, {state['feedback']}")
        lobby = state["lobby"]
        if lobby and lobby["page"] == "Prologue" and not lobby["busy"]:
            key("Enter")
        time.sleep(1)

    if not state["session"]["paused"]:
        key("Space")
        wait_for("paused observation", lambda s: s["session"]["paused"])
    # A regional overview keeps the map in frame without the fine viewport
    # water projection used at the closer birthplace-selection zoom.
    host.ask("focus", lon=2.3522, lat=48.8566, mpp=6000, value="north", timeout=90)
    capture("01-main")
    for index, page in enumerate(("register", "actions", "government", "forces",
                                  "finance", "telegraph", "crises"), 2):
        reply = host.ask("audit-page", value=page, timeout=90)
        if (reply["extra"] or {}).get("drawer") != page:
            raise RuntimeError(f"Native game did not open {page}")
        capture(f"{index:02}-{page}")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.exe, args.data, output = args.exe.resolve(), args.data.resolve(), args.output.resolve()
    args.profile = "Wave10VisualAudit"
    args.terrain_candidate = None
    output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix="wwo-wave10-") as temp:
        local = Path(temp) / "localappdata"
        local.mkdir()
        os.environ["LOCALAPPDATA"] = str(local)
        try:
            with Observer(args, output, play=True, offscreen=True, extra_args=("--observe-warp",),
                          log_path=output / "render.log") as host:
                capture_game(host, output)
        finally:
            reports = local / "WWO-Rust-Candidate" / "reports"
            if reports.is_dir():
                shutil.copytree(reports, output / "diagnostics")


if __name__ == "__main__":
    main()
