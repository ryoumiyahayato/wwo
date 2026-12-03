"""Capture native game frames rendered into the Windows WARP texture."""
from argparse import ArgumentParser
import os
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
import time

from PIL import Image, ImageChops

from capture_z7_pages import Observer, write


FRANCE = "state:country_fra"
FRENCH_OFFICEHOLDER = "person:historical_emile_loubet"
SETTLEMENT_LIMIT = 21 * 1440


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
        session = state["session"] or {}
        raise TimeoutError(
            f"{label}: {state['date']}, minute={session.get('total_minutes')}, "
            f"paused={session.get('paused')}, speed={session.get('speed')}, "
            f"{state['lobby']}, {state['audit']}, {state['feedback']}"
        )

    def key(value):
        host.ask("key", value=value, timeout=90)

    def click(x, y):
        return host.ask("click", x=x, y=y, timeout=90)["state"]

    def focus(mpp):
        return host.ask("focus", lon=2.3522, lat=48.8566, mpp=mpp,
                        value="north", timeout=90)["state"]

    def click_drawer(frame, button, page):
        point = frame["audit"][button]
        if point is None:
            raise RuntimeError(f"{page}: the preceding frame has no {button} hit target")
        state = click(*point)
        if state["audit"]["drawer"] != page:
            raise RuntimeError(f"{page}: click opened {state['audit']['drawer']} at {point}")

    def capture(label, page=None):
        reply = host.ask("capture", label=label, timeout=120)
        state = reply["state"]
        png = output / f"{label}.png"
        write(output / f"{label}.json", reply)
        if not state["gameplay_ready"]:
            raise RuntimeError(f"{label}: native gameplay is not ready")
        if not state["session"]["written_access"]:
            raise RuntimeError(f"{label}: language gate (无法阅读此语言)")
        audit = state["audit"]
        if not state["session"]["paused"] or audit["event_pending"]:
            raise RuntimeError(f"{label}: the world is running or a historical event covers the view")
        if page == "bargaining":
            if not audit["bargaining"]:
                raise RuntimeError(f"{label}: the native bargaining view did not render")
        elif audit["bargaining"] or audit["drawer"] != (page or "closed"):
            raise RuntimeError(f"{label}: unexpected native view {audit}")
        elif page and audit["rows"] < 2:
            raise RuntimeError(f"{label}: native drawer did not render its content")
        required_content = {"telegraph": "has_dispatches", "crises": "has_local_crises"}.get(page)
        if required_content and not audit[required_content]:
            raise RuntimeError(f"{label}: native drawer is missing {required_content}")
        reported_png = (reply["extra"] or {}).get("png", "")
        if Path(reported_png).name != png.name:
            raise RuntimeError(f"{label}: observer did not confirm {png.name}")
        fraction = validate_png(png, tuple(state["viewport"]))
        print(f"Captured {png.name} on {state['gpu']}, {fraction:.2%} non-black pixels", flush=True)
        return state

    def lobby_at(state, page, stage=None):
        lobby = state["lobby"]
        return (lobby is not None and lobby["page"] == page and not lobby["busy"]
                and (stage is None or lobby["opening_stage"] == stage))

    # Open the registered French officeholder through the same control as normal play.
    state = wait_for("main menu", lambda s: lobby_at(s, "Home") and s["lobby"]["ready"], timeout=420)
    print(f"Native offscreen renderer initialized on {state['gpu']}", flush=True)
    key("Enter")
    state = wait_for("country selection", lambda s: lobby_at(s, "Selection", "Globe")
                     and s["lobby"]["selection_ready"])
    width, height = state["viewport"]
    click(width / 2, height / 2)
    wait_for("country directory", lambda s: lobby_at(s, "Selection", "Directory")
             and s["lobby"]["globe_settled"])
    state = focus(1500)
    click(width * state["lobby"]["globe_center"], height / 2)
    state = wait_for("country profile", lambda s: lobby_at(s, "Selection", "Profile"))
    polity = state["lobby"]["opening_polity"]
    if polity != FRANCE:
        raise RuntimeError(f"Native selection opened {polity}, expected {FRANCE}")
    state = wait_for("French officeholder button", lambda s: lobby_at(s, "Selection", "Profile")
                     and s["lobby"]["officeholder_button"] is not None)
    click(*state["lobby"]["officeholder_button"])
    state = wait_for("normal game world", lambda s: s["gameplay_ready"] and s["session"] is not None
                     and s["audit"] is not None, timeout=180)
    if state["session"]["player"] != FRENCH_OFFICEHOLDER:
        raise RuntimeError(f"Unexpected native opening player: {state['session']['player']}")
    if not state["session"]["written_access"]:
        raise RuntimeError("The opening officeholder cannot read the local language (无法阅读此语言)")

    def settled(state):
        session = state["session"]
        audit = state["audit"]
        if state["feedback"].startswith("游戏时钟推进失败"):
            raise RuntimeError(state["feedback"])
        if audit["event_pending"]:
            key("Escape")  # Defer the modal through its normal control.
        elif audit["has_dispatches"] and audit["has_local_crises"] and session["total_minutes"] >= 1440:
            if session["paused"]:
                return True
            key("0")
        elif session["total_minutes"] >= SETTLEMENT_LIMIT:
            raise RuntimeError(f"No capture-ready dispatch and local crisis by day 21: {audit}")
        elif session["paused"] or session["speed"] != 4:
            key("4")
        return False

    wait_for("paused world with live dispatches and local crises", settled, timeout=420)
    # Keep the production HUD at the same regional framing for all nine views.
    focus(6000)
    frame = capture("01-main")
    click_drawer(frame, "register_button", "register")
    capture("02-register", "register")
    for index, page in enumerate(("actions", "government", "forces", "finance", "telegraph"), 3):
        reply = host.ask("audit-page", value=page, timeout=90)
        if (reply["extra"] or {}).get("drawer") != page or reply["state"]["audit"]["drawer"] != page:
            raise RuntimeError(f"Native game did not open {page}")
        frame = capture(f"{index:02}-{page}", page)
    click_drawer(frame, "crisis_button", "crises")
    capture("08-crises", "crises")
    reply = host.ask("audit-bargaining", timeout=90)
    if (reply["extra"] or {}).get("meeting") is not True or not reply["state"]["audit"]["bargaining"]:
        raise RuntimeError("Native trade meeting did not open")
    capture("09-bargaining-balance", "bargaining")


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
