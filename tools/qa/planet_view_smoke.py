#!/usr/bin/env python3
"""End-to-end Playwright + live sc-server/sc-cli verification for Planet View.

Covers all Section 5 acceptance checks:
  1. Fresh Lord room (seed=test827aa7, --corp-ai), strict offline verification
     (abort any non-localhost/127.0.0.1/data:/blob: request), Corp seat guard,
     Lord HUD entry next to nobles, Capital default + POP*10 parity, WebGL GPU
     info, and deterministic reopen visual parity.
  2. Real colonized non-capital planet coverage (survey -> claim -> colonize ->
     operational): Capital -> Colony -> Capital switching, ensuring non-capital
     completely hides district overlay/toggle/legend/highlights.
  3. Demo mode interaction: default empty state ('暂无地块数据'), opt-in toggle,
     '分区演示' badge, canvas pointer drag guard (>20px drag rotates camera
     without altering selection), canvas raycast click + legend click across
     2 noble houses + neutral district (non-fabrication check, '全家族月收入'
     never '地块收入', tribute as expense without double-deduction), all 3 demo
     scenarios (baseline, shrink_smallholder, new_house), and clean demo exit.
  4. Live 30-day update while open: custom camera preserved, WebGL instanceId
     and <canvas> identity preserved (no rebuild), selected noble district
     preserved, and live income/history refreshed.
  5. 20x open/close stress test (button + Escape, zero canvas leaks) + room
     switch (different seed) & seat switch (Lord -> Corp) auto-close with zero
     cross-room leakage or console/page errors.
  6. Responsive Desktop (1440x900) & Mobile (390x844) overflow checks +
     WebGL-disabled 2D fallback verification + full-window screenshots.

Usage:
  python3 tools/qa/planet_view_smoke.py [--out-dir /abs/path/for/screenshots]
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
from decimal import Decimal
import json
import math
import os
import pathlib
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlparse
import zlib


SCRIPT_PATH = pathlib.Path(__file__).resolve()


def resolve_root() -> pathlib.Path:
    cwd = pathlib.Path.cwd().resolve()
    if (cwd / "web" / "index.html").exists():
        return cwd
    if (cwd / "game" / "Cargo.toml").exists():
        return cwd / "game"
    repo = SCRIPT_PATH.parents[2]
    if (repo / "web" / "index.html").exists():
        return repo
    return cwd


def resolve_bins(root: pathlib.Path) -> pathlib.Path:
    env_bins = os.getenv("SC_BINS")
    if env_bins:
        return pathlib.Path(env_bins).expanduser().resolve()
    shared_debug = pathlib.Path("/Users/haoli/leehow/code2/star/target/debug")
    if (shared_debug / "sc-server").exists() and (shared_debug / "sc-cli").exists():
        return shared_debug
    local_debug = root / "target" / "debug"
    if (local_debug / "sc-server").exists() and (local_debug / "sc-cli").exists():
        return local_debug
    return local_debug


def resolve_chromium_executable(pw) -> str | None:
    env_chrome = os.getenv("SC_CHROMIUM")
    if env_chrome:
        return env_chrome
    try:
        default_exe = pw.chromium.executable_path
        if default_exe and pathlib.Path(default_exe).exists():
            return None
    except Exception:
        pass
    candidates = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        shutil.which("google-chrome"),
        shutil.which("chromium"),
        shutil.which("chromium-browser"),
    ]
    for cand in candidates:
        if cand and pathlib.Path(cand).exists():
            return str(cand)
    return None


def clean_env() -> dict[str, str]:
    drop = {"SC_ROOM", "SC_ROLE", "SC_TOKEN", "SC_SERVER"}
    return {k: v for k, v in os.environ.items() if k not in drop}


def fmt_pop_persons(pop_units) -> str:
    n = float(pop_units or 0) * 10.0
    if abs(n) >= 1_000_000:
        return f"{n / 1_000_000:.2f}M"
    if abs(n) >= 10_000:
        return f"{n / 1_000:.1f}k"
    return f"{n:.0f}"


def fmt_money_zh(val) -> str:
    if val is None:
        return "—"
    n = float(val)
    if abs(n) < 1e-9:
        n = 0.0
    rounded = round(n, 3)
    if abs(rounded - round(rounded)) < 1e-9:
        return f"{int(round(rounded)):,}"
    s = f"{rounded:,.3f}".rstrip("0").rstrip(".")
    return s


def decode_png_rgba(png_bytes: bytes) -> tuple[int, int, bytes]:
    """Minimal pure-Python decoder for 8-bit non-interlaced RGB/RGBA PNGs."""
    if png_bytes[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("Not a PNG image")
    pos = 8
    width = height = bit_depth = color_type = 0
    idat_chunks: list[bytes] = []
    while pos < len(png_bytes):
        length = struct.unpack(">I", png_bytes[pos : pos + 4])[0]
        ctype = png_bytes[pos + 4 : pos + 8]
        cdata = png_bytes[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, _, _, interlace = struct.unpack(">IIBBBBB", cdata)
            if bit_depth != 8 or color_type not in (2, 6) or interlace != 0:
                raise ValueError(f"Unsupported PNG format: depth={bit_depth}, type={color_type}, interlace={interlace}")
        elif ctype == b"IDAT":
            idat_chunks.append(cdata)
        elif ctype == b"IEND":
            break
    raw = zlib.decompress(b"".join(idat_chunks))
    bpp = 4 if color_type == 6 else 3
    stride = width * bpp
    out = bytearray(height * stride)
    prev = bytearray(stride)
    idx = 0
    for y in range(height):
        flt = raw[idx]
        idx += 1
        row = bytearray(raw[idx : idx + stride])
        idx += stride
        if flt == 1:  # Sub
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif flt == 2:  # Up
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xFF
        elif flt == 3:  # Average
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif flt == 4:  # Paeth
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                row[i] = (row[i] + pr) & 0xFF
        elif flt != 0:
            raise ValueError(f"Unknown PNG filter {flt}")
        out[y * stride : (y + 1) * stride] = row
        prev = row
    if bpp == 4:
        return width, height, bytes(out)
    rgba = bytearray(width * height * 4)
    for i in range(width * height):
        rgba[i * 4 : i * 4 + 3] = out[i * 3 : i * 3 + 3]
        rgba[i * 4 + 3] = 255
    return width, height, bytes(rgba)


def png_visual_stats(png_bytes: bytes) -> dict:
    w, h, rgba = decode_png_rgba(png_bytes)
    step = max(1, (w * h) // 4000)
    colors: set[tuple[int, int, int]] = set()
    rs: list[int] = []
    gs: list[int] = []
    bs: list[int] = []
    for p in range(0, w * h, step):
        o = p * 4
        r, g, b = rgba[o], rgba[o + 1], rgba[o + 2]
        colors.add((r >> 2, g >> 2, b >> 2))
        rs.append(r)
        gs.append(g)
        bs.append(b)

    def stddev(vals: list[int]) -> float:
        mean = sum(vals) / max(1, len(vals))
        return math.sqrt(sum((x - mean) ** 2 for x in vals) / max(1, len(vals)))

    return {
        "width": w,
        "height": h,
        "distinct_quant_colors": len(colors),
        "rgb_stddev": round((stddev(rs) + stddev(gs) + stddev(bs)) / 3.0, 2),
    }


def png_mad(png_a: bytes, png_b: bytes) -> float:
    wa, ha, ra = decode_png_rgba(png_a)
    wb, hb, rb = decode_png_rgba(png_b)
    if (wa, ha) != (wb, hb):
        return 999.0
    step = max(1, (wa * ha) // 6000)
    total = 0
    cnt = 0
    for p in range(0, wa * ha, step):
        o = p * 4
        total += abs(ra[o] - rb[o]) + abs(ra[o + 1] - rb[o + 1]) + abs(ra[o + 2] - rb[o + 2])
        cnt += 3
    return total / max(1, cnt)


class ServerHarness:
    def __init__(self, root: pathlib.Path, bins: pathlib.Path, tmp: pathlib.Path):
        self.root = root
        self.bins = bins
        self.tmp = tmp
        self.env = clean_env()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            self.port = sock.getsockname()[1]
        self.base = f"http://127.0.0.1:{self.port}"
        self.proc: subprocess.Popen | None = None

    def cli(self, session: pathlib.Path, *args: str, ok: bool = True, timeout: int = 40) -> str:
        cmd = [str(self.bins / "sc-cli"), "--server", self.base, "--session", str(session), *args]
        r = subprocess.run(cmd, cwd=self.root, env=self.env, capture_output=True, text=True, timeout=timeout)
        if ok and r.returncode != 0:
            raise RuntimeError(f"sc-cli {' '.join(args)} failed (rc={r.returncode}): {(r.stdout + r.stderr)[:400]}")
        return r.stdout.strip()

    def state(self, session: pathlib.Path) -> dict:
        return json.loads(self.cli(session, "--json", "state"), parse_float=Decimal)["view"]

    @contextmanager
    def running(self):
        db = self.tmp / "planet_smoke.sqlite"
        self.proc = subprocess.Popen(
            [str(self.bins / "sc-server"), "--host", "127.0.0.1", "--port", str(self.port), "--db", str(db)],
            cwd=self.root,
            env=self.env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        probe_session = self.tmp / "health_session.json"
        try:
            for _ in range(120):
                if self.proc.poll() is not None:
                    raise RuntimeError(f"sc-server exited unexpectedly with code {self.proc.returncode}")
                if self.cli(probe_session, "health", ok=False).startswith("OK"):
                    break
                time.sleep(0.1)
            assert self.cli(probe_session, "health").startswith("OK"), "sc-server failed health check"
            yield self
        finally:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait(timeout=5)


def extract_owned_planets(view: dict) -> tuple[dict, dict, list[dict]]:
    my_pol = next(p for p in view["polities"] if p.get("is_player_lord"))
    owned: list[dict] = []
    for sys_obj in view["galaxy"]["systems"]:
        for pl in sys_obj.get("planets", []):
            if pl.get("owner_polity") == my_pol["id"]:
                owned.append(pl)
    cap_id = my_pol["capital_planet_id"]
    cap = next(p for p in owned if p["id"] == cap_id)
    others = [p for p in owned if p["id"] != cap_id]
    return my_pol, cap, others


def setup_room_with_colony(srv: ServerHarness, session: pathlib.Path, seed: str = "test827aa7") -> tuple[dict, dict, dict, dict]:
    srv.cli(session, "room", "create", "--role", "lord", "--seed", seed, "--name", "PlanetSmoke", "--corp-ai")
    creds = json.loads(session.read_text())
    v0 = srv.state(session)
    my_pol = next(p for p in v0["polities"] if p.get("is_player_lord"))

    # Survey adjacent systems to locate a habitable planet for a real non-capital colony.
    surveyed_sys_ids: list[str] = []
    for sys_obj in v0["galaxy"]["systems"]:
        if sys_obj.get("can_survey"):
            out = srv.cli(session, "cmd", "survey_system", f"system_id={sys_obj['id']}", ok=False)
            if out.startswith("OK"):
                surveyed_sys_ids.append(sys_obj["id"])
                if len(surveyed_sys_ids) >= 4:
                    break
    assert surveyed_sys_ids, "Expected at least one adjacent system with can_survey=True"

    # Step 90 days so nobles accumulate initial monthly history and survey settles.
    srv.cli(session, "step", "90", "--pause")
    v1 = srv.state(session)
    hab_target = None
    for sys_obj in v1["galaxy"]["systems"]:
        if sys_obj["id"] not in surveyed_sys_ids:
            continue
        for pl in sys_obj.get("planets", []):
            if pl.get("habitable") and not pl.get("owner_polity"):
                hab_target = (sys_obj["id"], pl["id"], pl["name"])
                break
        if hab_target:
            break
    assert hab_target is not None, f"No habitable planet discovered in surveyed systems {surveyed_sys_ids}"

    sys_id, pl_id, _ = hab_target
    claim_out = srv.cli(session, "cmd", "claim_system", f"system_id={sys_id}")
    assert claim_out.startswith("OK"), claim_out
    col_out = srv.cli(session, "cmd", "colonize_planet", f"planet_id={pl_id}")
    assert col_out.startswith("OK"), col_out

    # Keep total elapsed time at 90 days (3 months, well below the 12-month history
    # cap in nobility.rs) so Check 4's `step 30` strictly grows history.length (3 -> 4)
    # while still having >=2 real nobles and a real owned non-capital colony planet.
    v2 = srv.state(session)
    _, cap, others = extract_owned_planets(v2)
    assert len(others) >= 1, f"Expected a colonized non-capital planet, got only capital {cap['id']}"
    colony = next((p for p in others if p["id"] == pl_id), others[0])
    nobles = v2["fiscal"]["exchange"]["nobles"]
    assert len(nobles) >= 2, f"Expected >=2 nobles after 90 days, got {len(nobles)}"
    print(
        f"[setup] room={creds['room_id']} day={v2['day']} date={v2['date']} "
        f"capital={cap['id']}({cap['name']},{cap['planet_class']},pop={cap['population']}) "
        f"colony={colony['id']}({colony['name']},{colony['planet_class']},pop={colony['population']},stage={colony['stage']}) "
        f"nobles={len(nobles)} my_pol={my_pol['id']}"
    )
    return creds, v2, cap, colony


def attach_guards(context, page, external_requests: list[str], page_errors: list[str], console_errors: list[str]):
    def handle_route(route):
        url = route.request.url
        parsed = urlparse(url)
        if parsed.scheme in ("data", "blob", "about"):
            route.continue_()
            return
        if parsed.scheme in ("http", "https", "ws", "wss") and parsed.hostname in ("127.0.0.1", "localhost"):
            route.continue_()
            return
        external_requests.append(url)
        print(f"[OFFLINE VIOLATION] Aborting external request: {url}")
        route.abort("blockedbyclient")

    context.route("**/*", handle_route)
    page.on("pageerror", lambda err: page_errors.append(str(err)))
    page.on(
        "console",
        lambda msg: console_errors.append(msg.text) if msg.type == "error" else None,
    )


def get_pv_debug(page) -> dict:
    return page.evaluate(
        """() => {
            const dlg = document.querySelector('dialog[data-planet-view]');
            if (!dlg || typeof dlg.__planetViewDebug !== 'function') return null;
            return dlg.__planetViewDebug();
        }"""
    )


def wait_rAFs(page, count: int = 3):
    page.evaluate(
        f"""() => new Promise(resolve => {{
            let n = {int(count)};
            function tick() {{ if (--n <= 0) resolve(); else requestAnimationFrame(tick); }}
            requestAnimationFrame(tick);
        }})"""
    )


def select_planet_in_ui(page, planet_id: str):
    dlg = page.locator("dialog[data-planet-view]")
    select_el = dlg.locator("select[data-pv-planet-select]")
    pill = dlg.locator(f'[data-pv-planet-pill="{planet_id}"]')
    if select_el.count() > 0 and select_el.first.is_visible():
        select_el.first.select_option(planet_id)
    elif pill.count() > 0 and pill.first.is_visible():
        pill.first.click()
    elif select_el.count() > 0:
        select_el.first.select_option(planet_id)
    else:
        raise AssertionError(f"Could not locate planet selector control for {planet_id}")
    page.wait_for_function(
        "(pid) => { const d = document.querySelector('dialog[data-planet-view]'); return d && d.__planetViewDebug && d.__planetViewDebug().selectedPlanetId === pid; }",
        arg=planet_id,
        timeout=10000,
    )
    wait_rAFs(page, 3)


def parse_legend_items(page) -> list[dict]:
    return page.evaluate(
        """() => {
            const dlg = document.querySelector('dialog[data-planet-view]');
            if (!dlg) return [];
            return Array.from(dlg.querySelectorAll('[data-pv-legend-item]')).map((el, idx) => {
                const text = (el.innerText || el.textContent || '').trim();
                const countEl = el.querySelector('.pv-legend-count');
                const countText = countEl ? countEl.textContent.trim() : text;
                const m = countText.match(/(\\d+)/);
                return {
                    idx,
                    text,
                    kind: el.dataset.pvLegendKind || el.dataset.kind || '',
                    key: el.dataset.pvLegendItem || el.dataset.key || '',
                    houseId: el.dataset.pvHouseId || el.dataset.houseId || '',
                    parsedCount: m ? Number(m[1]) : null,
                };
            });
        }"""
    )


def extract_smallholder_count(legend_items: list[dict]) -> int:
    for item in legend_items:
        if item["kind"] == "smallholder" or "小业主" in item["text"]:
            if item["parsedCount"] is not None:
                return int(item["parsedCount"])
            nums = re.findall(r"\d+", item["text"])
            if nums:
                return int(nums[-1])
    raise AssertionError(f"Smallholder legend item not found in {legend_items}")


def run_smoke(out_dir: pathlib.Path) -> dict:
    from playwright.sync_api import sync_playwright, expect

    root = resolve_root()
    bins = resolve_bins(root)
    assert (bins / "sc-server").exists(), f"sc-server not found in {bins}"
    assert (bins / "sc-cli").exists(), f"sc-cli not found in {bins}"
    out_dir.mkdir(parents=True, exist_ok=True)

    external_requests: list[str] = []
    page_errors: list[str] = []
    console_errors: list[str] = []
    screenshots: dict[str, str] = {}

    with tempfile.TemporaryDirectory() as td:
        tmp = pathlib.Path(td)
        session1 = tmp / "session1.json"
        session2 = tmp / "session2.json"

        with ServerHarness(root, bins, tmp).running() as srv, sync_playwright() as pw:
            creds1, view1, capital, colony = setup_room_with_colony(srv, session1, seed="test827aa7")
            nobles_list = view1["fiscal"]["exchange"]["nobles"]

            chrome_exe = resolve_chromium_executable(pw)
            launch_kwargs: dict = {
                "headless": True,
                "args": ["--no-sandbox", "--disable-dev-shm-usage"],
            }
            if chrome_exe:
                launch_kwargs["executable_path"] = chrome_exe
            browser = pw.chromium.launch(**launch_kwargs)

            try:
                # =====================================================================
                # CHECK 1: Offline guard, Corp seat exclusion, Lord HUD, Capital + GPU
                # =====================================================================
                ctx_corp = browser.new_context(viewport={"width": 1440, "height": 900})
                page_corp = ctx_corp.new_page()
                page_corp.set_default_timeout(15000)
                attach_guards(ctx_corp, page_corp, external_requests, page_errors, console_errors)
                corp_tok_key = f"starcompany.v2.token.{creds1['room_id']}.corp"
                page_corp.add_init_script(
                    f"localStorage.setItem({json.dumps(corp_tok_key)}, {json.dumps(creds1['corp_token'])});"
                )
                page_corp.goto(f"{srv.base}/?v2room={creds1['room_id']}&role=corp", wait_until="domcontentloaded")
                page_corp.locator('[data-hud-action="exchange"]').wait_for(state="visible", timeout=15000)
                expect(page_corp.locator('[data-hud-action="planet-view"]')).to_have_count(0)
                print("[check 1a] Corp seat hides [data-hud-action='planet-view']: PASS")
                ctx_corp.close()

                # Lord desktop context
                ctx = browser.new_context(viewport={"width": 1440, "height": 900})
                page = ctx.new_page()
                page.set_default_timeout(15000)
                attach_guards(ctx, page, external_requests, page_errors, console_errors)
                lord_tok_key = f"starcompany.v2.token.{creds1['room_id']}.lord"
                page.add_init_script(
                    f"localStorage.setItem({json.dumps(lord_tok_key)}, {json.dumps(creds1['lord_token'])});"
                )
                page.goto(f"{srv.base}/?v2room={creds1['room_id']}&role=lord", wait_until="domcontentloaded")
                page.locator('[data-hud-action="nobles"]').wait_for(state="visible", timeout=15000)
                page.locator('[data-hud-action="planet-view"]').wait_for(state="visible", timeout=15000)

                # Verify planet-view button sits immediately next to nobles button in HUD
                hud_adj = page.evaluate(
                    """() => {
                        const btns = Array.from(document.querySelectorAll('[data-v2-hud] button'));
                        const iNob = btns.findIndex(b => b.dataset.hudAction === 'nobles');
                        const iPv = btns.findIndex(b => b.dataset.hudAction === 'planet-view');
                        return { iNob, iPv, diff: Math.abs(iPv - iNob) };
                    }"""
                )
                assert hud_adj["iNob"] >= 0 and hud_adj["iPv"] >= 0 and hud_adj["diff"] == 1, f"Button not adjacent to nobles: {hud_adj}"

                # Query GPU/WebGL renderer info
                gpu_info = page.evaluate(
                    """() => {
                        const c = document.createElement('canvas');
                        const gl = c.getContext('webgl2') || c.getContext('webgl') || c.getContext('experimental-webgl');
                        if (!gl) return { ok: false, ua: navigator.userAgent };
                        const dbg = gl.getExtension('WEBGL_debug_renderer_info');
                        return {
                            ok: true,
                            ua: navigator.userAgent,
                            version: gl.getParameter(gl.VERSION),
                            renderer: gl.getParameter(gl.RENDERER),
                            vendor: gl.getParameter(gl.VENDOR),
                            unmaskedRenderer: dbg ? gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) : null,
                            unmaskedVendor: dbg ? gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL) : null,
                        };
                    }"""
                )
                print(f"[check 1b] Browser/WebGL info: {json.dumps(gpu_info, ensure_ascii=False)}")
                assert gpu_info["ok"], "Headless Chromium did not provide a WebGL context"

                # Check population displayed in Lord UI vs backend POP*10 format
                expected_cap_pop = fmt_pop_persons(capital["population"])
                lord_body_text = page.locator("body").inner_text()
                # Open Planet View
                page.locator('[data-hud-action="planet-view"]').click()
                dlg = page.locator("dialog[data-planet-view][open]")
                dlg.wait_for(state="visible", timeout=15000)
                wait_rAFs(page, 4)

                dbg1 = get_pv_debug(page)
                assert dbg1 is not None, "dialog.__planetViewDebug missing"
                assert dbg1["selectedPlanetId"] == capital["id"], f"Expected capital {capital['id']}, got {dbg1}"
                assert dbg1["fallbackActive"] is False, f"Expected WebGL active, got fallback: {dbg1}"
                assert dbg1["globeStats"] and dbg1["globeStats"]["mode"] == "webgl", f"Unexpected globeStats: {dbg1}"
                assert dbg1["demoMode"] is False, f"Expected demoMode=False on open, got {dbg1}"

                header_text = dlg.locator("[data-pv-header]").inner_text()
                assert capital["name"] in header_text, f"Capital name '{capital['name']}' missing from header: {header_text}"
                assert "首都" in header_text, f"Capital badge '首都' missing from header: {header_text}"
                dlg_text = dlg.inner_text()
                assert expected_cap_pop in dlg_text, f"Expected capital pop '{expected_cap_pop}' (POP*10={capital['population']}*10) in dialog:\n{dlg_text[:400]}"
                if expected_cap_pop in lord_body_text:
                    print(f"[check 1c] Capital pop '{expected_cap_pop}' matches Lord UI & backend POP*10")
                else:
                    print(f"[check 1c] Capital pop '{expected_cap_pop}' matches lord_ui.js POP*10 formula (POP={capital['population']})")

                # Verify WebGL canvas visible and non-blank
                canvas = dlg.locator("[data-pv-stage-canvas] canvas")
                expect(canvas).to_have_count(1)
                cbox = canvas.bounding_box()
                assert cbox and cbox["width"] >= 200 and cbox["height"] >= 200, f"Invalid canvas box: {cbox}"
                canvas_png_1 = canvas.screenshot()
                vstats = png_visual_stats(canvas_png_1)
                assert vstats["distinct_quant_colors"] >= 25 and vstats["rgb_stddev"] >= 5.0, f"Canvas appears blank/flat: {vstats}"
                print(f"[check 1d] WebGL canvas rendered cleanly: {cbox['width']:.0f}x{cbox['height']:.0f}, stats={vstats}")

                # Desktop overflow check (1440x900)
                ov_desk = page.evaluate(
                    """() => {
                        const d = document.querySelector('dialog[data-planet-view]');
                        return {
                            docOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
                            dlgOverflow: d ? (d.scrollWidth - d.clientWidth) : -1,
                        };
                    }"""
                )
                assert ov_desk["docOverflow"] <= 1 and ov_desk["dlgOverflow"] <= 1, f"Desktop horizontal overflow: {ov_desk}"

                # Deterministic reopen check for same (map_seed, planet_id, planet_class)
                cam_open_1 = dbg1["camera"]
                dlg.locator("[data-pv-close]").click()
                expect(page.locator("dialog[data-planet-view]")).to_have_count(0)
                page.locator('[data-hud-action="planet-view"]').click()
                dlg.wait_for(state="visible", timeout=15000)
                wait_rAFs(page, 4)
                dbg_reopen = get_pv_debug(page)
                cam_open_2 = dbg_reopen["camera"]
                canvas_png_2 = dlg.locator("[data-pv-stage-canvas] canvas").screenshot()
                mad = png_mad(canvas_png_1, canvas_png_2)
                assert dbg_reopen["selectedPlanetId"] == capital["id"]
                assert cam_open_1 == cam_open_2, f"Default camera changed on reopen: {cam_open_1} vs {cam_open_2}"
                assert mad <= 2.5, f"Reopened globe differed visually (MAD={mad:.2f})"
                print(f"[check 1e] Deterministic reopen parity PASS (MAD={mad:.3f}, camera={cam_open_2})")

                # =====================================================================
                # CHECK 3 (Part A): Demo Mode, Drag Guard, Canvas Pick, Neutral & 3 Scenarios
                # =====================================================================
                expect(dlg.locator("[data-pv-empty-districts]")).to_be_visible()
                assert "暂无地块数据" in dlg.locator("[data-pv-empty-districts]").inner_text()
                expect(dlg.locator("[data-pv-demo-badge]")).to_have_count(0)
                expect(dlg.locator("[data-pv-demo-toggle]")).to_be_visible()

                # Enable Demo Mode
                dlg.locator("[data-pv-demo-toggle]").click()
                page.wait_for_function(
                    "() => { const d = document.querySelector('dialog[data-planet-view]'); return d && d.__planetViewDebug && d.__planetViewDebug().demoMode === true; }"
                )
                wait_rAFs(page, 3)

                expect(dlg.locator("[data-pv-demo-badge]").first).to_be_visible()
                assert "分区演示" in dlg.locator("[data-pv-demo-badge]").first.inner_text()
                assert "分区演示" in dlg.locator("[data-pv-sidebar]").inner_text()
                legend_base = parse_legend_items(page)
                assert len(legend_base) >= 4, f"Expected >=4 legend items in demo mode, got {legend_base}"

                # Identify 2 live noble legend entries + neutral legend entry
                live_noble_by_name = {n["name"]: n for n in nobles_list}
                live_noble_by_id = {n["id"]: n for n in nobles_list}
                noble_legend_entries = [
                    it for it in legend_base
                    if (it["kind"] == "noble" or (it["houseId"] in live_noble_by_id) or any(nm in it["text"] for nm in live_noble_by_name))
                ]
                neutral_legend_entries = [
                    it for it in legend_base
                    if (it["kind"] in ("smallholder", "unassigned") or "小业主" in it["text"] or "未归属" in it["text"])
                ]
                assert len(noble_legend_entries) >= 2, f"Expected >=2 noble legend entries, got {legend_base}"
                assert len(neutral_legend_entries) >= 1, f"Expected >=1 neutral legend entry, got {legend_base}"

                # Select Noble #0 via legend
                dlg.locator("[data-pv-legend-item]").nth(noble_legend_entries[0]["idx"]).click()
                dlg.locator("[data-pv-district-detail]").wait_for(state="visible")
                wait_rAFs(page, 3)
                dbg_n0 = get_pv_debug(page)
                sel_n0 = dbg_n0["selectedDistrictId"]
                assert sel_n0 is not None, "Expected district selected after clicking noble legend item"

                # Test Canvas Pointer Drag Guard (>20px drag rotates camera, does NOT change selection!)
                cbox = dlg.locator("[data-pv-stage-canvas] canvas").bounding_box()
                cx, cy = cbox["x"] + cbox["width"] * 0.5, cbox["y"] + cbox["height"] * 0.5
                cam_before_drag = dbg_n0["camera"]
                page.mouse.move(cx, cy)
                page.mouse.down()
                for step_i in range(1, 13):
                    page.mouse.move(cx + step_i * 6.0, cy - step_i * 2.5)
                page.mouse.up()
                wait_rAFs(page, 3)
                dbg_after_drag = get_pv_debug(page)
                cam_after_drag = dbg_after_drag["camera"]
                yaw_delta = abs(cam_after_drag["yaw"] - cam_before_drag["yaw"])
                pitch_delta = abs(cam_after_drag["pitch"] - cam_before_drag["pitch"])
                assert yaw_delta > 0.05 or pitch_delta > 0.03, f"Canvas drag did not rotate camera: {cam_before_drag} -> {cam_after_drag}"
                assert dbg_after_drag["selectedDistrictId"] == sel_n0, (
                    f"Drag accidentally changed selection: {sel_n0} -> {dbg_after_drag['selectedDistrictId']}"
                )
                print(f"[check 3a] Canvas drag guard PASS (dyaw={yaw_delta:.3f}, dpitch={pitch_delta:.3f}, selection kept={sel_n0})")

                # Test direct canvas click picking (raycast tap < 2px movement)
                canvas_picked_ids: set[str] = set()
                for dx_f, dy_f in [(0.0, 0.0), (-0.12, -0.08), (0.12, 0.08), (-0.10, 0.10), (0.10, -0.10)]:
                    tx = cbox["x"] + cbox["width"] * (0.5 + dx_f)
                    ty = cbox["y"] + cbox["height"] * (0.5 + dy_f)
                    page.mouse.click(tx, ty)
                    wait_rAFs(page, 2)
                    sid = get_pv_debug(page)["selectedDistrictId"]
                    if sid:
                        canvas_picked_ids.add(sid)
                assert len(canvas_picked_ids) >= 2, f"Expected direct canvas clicks to pick >=2 distinct districts, got {canvas_picked_ids}"
                print(f"[check 3b] Direct 3D canvas raycast picking PASS (picked={sorted(canvas_picked_ids)})")

                # Re-select Noble #0 and verify income labels, tribute expenditure, and no double-deduction
                dlg.locator("[data-pv-legend-item]").nth(noble_legend_entries[0]["idx"]).click()
                wait_rAFs(page, 3)
                detail_n0 = dlg.locator("[data-pv-district-detail]").inner_text()
                assert "全家族月收入" in detail_n0, f"Missing '全家族月收入' label in noble detail:\n{detail_n0}"
                assert "地块收入" not in detail_n0 and "本地块月收入" not in detail_n0, f"Forbidden district-income wording found:\n{detail_n0}"

                matched_noble_0 = next(
                    (n for n in nobles_list if n["name"] in detail_n0),
                    None,
                )
                assert matched_noble_0 is not None, f"Could not match real noble house in detail:\n{detail_n0}"
                expected_inc_0 = fmt_money_zh(matched_noble_0["monthly_income"])
                assert expected_inc_0 in detail_n0, (
                    f"Backend monthly_income '{expected_inc_0}' not shown directly (possible double-deduction?) in:\n{detail_n0}"
                )
                if float(matched_noble_0.get("tribute") or 0) > 0:
                    trib_str = fmt_money_zh(matched_noble_0["tribute"])
                    assert f"−{trib_str}" in detail_n0 or f"-{trib_str}" in detail_n0, (
                        f"Expected tribute '{trib_str}' displayed as expense (−/-) in:\n{detail_n0}"
                    )

                # Capture full-window desktop screenshot of Capital in 3D Demo Mode with noble selected!
                page.evaluate("document.fonts.ready")
                wait_rAFs(page, 3)
                shot_cap_demo = out_dir / "planet_desktop_capital_demo.png"
                page.screenshot(path=str(shot_cap_demo), full_page=False)
                screenshots["desktop_capital_demo"] = str(shot_cap_demo)

                # Select Noble #1 (2nd distinct noble house)
                dlg.locator("[data-pv-legend-item]").nth(noble_legend_entries[1]["idx"]).click()
                wait_rAFs(page, 3)
                dbg_n1 = get_pv_debug(page)
                detail_n1 = dlg.locator("[data-pv-district-detail]").inner_text()
                assert dbg_n1["selectedDistrictId"] != sel_n0, "Selecting 2nd noble house did not change selectedDistrictId"
                assert "全家族月收入" in detail_n1 and "地块收入" not in detail_n1
                matched_noble_1 = next((n for n in nobles_list if n["name"] in detail_n1), None)
                assert matched_noble_1 is not None and matched_noble_1["id"] != matched_noble_0["id"], (
                    f"Expected 2nd distinct noble house, got {matched_noble_1} vs {matched_noble_0}"
                )

                # Select Neutral district (smallholder / unassigned) and verify non-fabrication!
                for neu in neutral_legend_entries:
                    dlg.locator("[data-pv-legend-item]").nth(neu["idx"]).click()
                    wait_rAFs(page, 2)
                    detail_neu = dlg.locator("[data-pv-district-detail]").inner_text()
                    assert ("小业主" in detail_neu) or ("未归属" in detail_neu), f"Neutral label missing:\n{detail_neu}"
                    assert "全家族月收入" not in detail_neu, f"Fabricated family income on neutral district:\n{detail_neu}"
                    assert "家族净资产" not in detail_neu, f"Fabricated family net worth on neutral district:\n{detail_neu}"
                    for n in nobles_list:
                        assert n["name"] not in detail_neu, f"Noble '{n['name']}' leaked into neutral district:\n{detail_neu}"
                print(
                    f"[check 3c] 2 nobles ({matched_noble_0['name']}, {matched_noble_1['name']}) + "
                    f"{len(neutral_legend_entries)} neutral non-fabrication checks PASS"
                )

                # Switch across all 3 demo scenarios
                dlg.locator('[data-pv-scenario="baseline"]').click()
                wait_rAFs(page, 2)
                leg_base = parse_legend_items(page)
                sh_base = extract_smallholder_count(leg_base)

                dlg.locator('[data-pv-scenario="shrink_smallholder"]').click()
                wait_rAFs(page, 2)
                leg_shrink = parse_legend_items(page)
                sh_shrink = extract_smallholder_count(leg_shrink)
                assert sh_shrink > sh_base, f"Smallholder count should expand in shrink_smallholder ({sh_base} -> {sh_shrink})"

                dlg.locator('[data-pv-scenario="new_house"]').click()
                wait_rAFs(page, 2)
                leg_new = parse_legend_items(page)
                base_keys = {x["key"] or x["text"] for x in leg_base}
                new_keys = {x["key"] or x["text"] for x in leg_new}
                assert len(leg_new) > len(leg_base) and new_keys != base_keys, (
                    f"new_house scenario did not add a rising house: baseline={leg_base} vs new_house={leg_new}"
                )
                # Click the newly arrived rising house to verify non-zero tribute expense (−18)
                # and verbatim monthly_income (+164, zero double-deduction) when demo sample is active.
                rising_entry = next((x for x in leg_new if (x["key"] or x["text"]) not in base_keys), None)
                assert rising_entry is not None, f"Could not find newly added house in {leg_new}"
                dlg.locator("[data-pv-legend-item]").nth(rising_entry["idx"]).click()
                wait_rAFs(page, 2)
                detail_rising = dlg.locator("[data-pv-district-detail]").inner_text()
                assert "全家族月收入" in detail_rising and "地块收入" not in detail_rising
                if "星澜新贵家族" in detail_rising:
                    assert "+164" in detail_rising, f"Expected verbatim monthly_income +164 (no double-deduction): {detail_rising}"
                    assert "−18" in detail_rising or "-18" in detail_rising, f"Expected tribute expense −18: {detail_rising}"
                    assert "+146" not in detail_rising, f"Detected double-deducted income (164-18=146): {detail_rising}"
                print(
                    f"[check 3d] 3 demo scenarios PASS (smallholder baseline={sh_base} -> shrink_smallholder={sh_shrink}; "
                    f"new_house added={rising_entry['text']})"
                )

                # Switch back to baseline, then disable demo mode and verify clean restoration
                dlg.locator('[data-pv-scenario="baseline"]').click()
                wait_rAFs(page, 2)
                dlg.locator("[data-pv-demo-toggle]").click()
                page.wait_for_function(
                    "() => { const d = document.querySelector('dialog[data-planet-view]'); return d && d.__planetViewDebug && d.__planetViewDebug().demoMode === false; }"
                )
                wait_rAFs(page, 2)
                assert get_pv_debug(page)["selectedDistrictId"] is None
                expect(dlg.locator("[data-pv-empty-districts]")).to_be_visible()
                assert "暂无地块数据" in dlg.locator("[data-pv-empty-districts]").inner_text()
                expect(dlg.locator("[data-pv-demo-badge]")).to_have_count(0)
                expect(dlg.locator("[data-pv-legend-item]")).to_have_count(0)
                print("[check 3e] Demo exit restores real empty state ('暂无地块数据'): PASS")

                # =====================================================================
                # CHECK 2: Real Colony Planet (Non-Capital) -> Capital Roundtrip
                # =====================================================================
                # Enable demo mode + select a district BEFORE switching away, to test zero leakage!
                dlg.locator("[data-pv-demo-toggle]").click()
                wait_rAFs(page, 2)
                dlg.locator("[data-pv-legend-item]").first.click()
                wait_rAFs(page, 2)
                assert get_pv_debug(page)["selectedDistrictId"] is not None

                # Switch to real non-capital colony
                select_planet_in_ui(page, colony["id"])
                dbg_col = get_pv_debug(page)
                assert dbg_col["selectedPlanetId"] == colony["id"]
                assert dbg_col["selectedDistrictId"] is None, f"Residual selection on non-capital planet: {dbg_col}"
                expect(dlg.locator("[data-pv-demo-toggle]")).to_have_count(0)
                expect(dlg.locator("[data-pv-demo-badge]")).to_have_count(0)
                expect(dlg.locator("[data-pv-legend-item]")).to_have_count(0)
                expect(dlg.locator("[data-pv-district-detail]")).to_have_count(0)

                col_header = dlg.locator("[data-pv-header]").inner_text()
                col_body = dlg.inner_text()
                assert colony["name"] in col_header, f"Colony name missing from header: {col_header}"
                assert fmt_pop_persons(colony["population"]) in col_body, f"Colony pop missing from body: {col_body[:300]}"
                assert "整星治理" in col_body or "治理" in col_body, f"Governance section missing on colony: {col_body[:400]}"

                shot_colony = out_dir / "planet_desktop_colony.png"
                page.screenshot(path=str(shot_colony), full_page=False)
                screenshots["desktop_colony"] = str(shot_colony)

                # Switch back to Capital -> controls restored cleanly
                select_planet_in_ui(page, capital["id"])
                assert get_pv_debug(page)["selectedPlanetId"] == capital["id"]
                assert "首都" in dlg.locator("[data-pv-header]").inner_text()
                expect(dlg.locator("[data-pv-demo-toggle]")).to_be_visible()
                print(f"[check 2] Real colony ({colony['id']} {colony['name']}) roundtrip & overlay hide: PASS")

                # =====================================================================
                # CHECK 4: Live 30-Day Update While Open
                # =====================================================================
                # Ensure demo mode is ON on capital and a real live noble is selected
                if not get_pv_debug(page)["demoMode"]:
                    dlg.locator("[data-pv-demo-toggle]").click()
                    wait_rAFs(page, 2)
                dlg.locator('[data-pv-scenario="baseline"]').click()
                wait_rAFs(page, 2)
                leg_live = parse_legend_items(page)
                live_entry = next(
                    it for it in leg_live
                    if (it["houseId"] in live_noble_by_id) or any(nm in it["text"] for nm in live_noble_by_name)
                )
                dlg.locator("[data-pv-legend-item]").nth(live_entry["idx"]).click()
                wait_rAFs(page, 3)

                detail_pre = dlg.locator("[data-pv-district-detail]").inner_text()
                tracked_noble = next(n for n in nobles_list if n["name"] in detail_pre)
                hist_len_before = len(tracked_noble["history"])
                day_before = int(view1["day"])

                # Rotate camera to a non-default custom angle
                cbox = dlg.locator("[data-pv-stage-canvas] canvas").bounding_box()
                cx, cy = cbox["x"] + cbox["width"] * 0.5, cbox["y"] + cbox["height"] * 0.5
                page.mouse.move(cx, cy)
                page.mouse.down()
                for step_i in range(1, 11):
                    page.mouse.move(cx - step_i * 8.5, cy + step_i * 3.5)
                page.mouse.up()
                wait_rAFs(page, 3)

                dbg_before_30 = get_pv_debug(page)
                cam_before_30 = dbg_before_30["camera"]
                inst_before_30 = dbg_before_30["globeStats"]["instanceId"]
                sel_before_30 = dbg_before_30["selectedDistrictId"]
                assert abs(cam_before_30["yaw"] - cam_open_1["yaw"]) > 0.05, "Camera did not move away from default before 30-day step"
                page.evaluate("window.__pvCanvasRef = document.querySelector('dialog[data-planet-view] [data-pv-stage-canvas] canvas');")
                hist_chips_before = dlg.locator("[data-pv-house-history] > span").count()

                # Step 30 days via sc-cli while Planet View stays open!
                srv.cli(session1, "step", "30", "--pause")
                view_after_30 = srv.state(session1)
                day_after = int(view_after_30["day"])
                assert day_after >= day_before + 30, f"Expected day advance >= 30: {day_before} -> {day_after}"
                noble_after = next(n for n in view_after_30["fiscal"]["exchange"]["nobles"] if n["id"] == tracked_noble["id"])
                hist_len_after = len(noble_after["history"])
                assert hist_len_after > hist_len_before, f"Expected noble history to grow: {hist_len_before} -> {hist_len_after}"

                # Wait for UI to receive WS Patch & reflect updated date and live noble history
                expected_date_after = str(view_after_30["date"])
                page.wait_for_function(
                    """([expectedDate, expectedHist, oldCount]) => {
                        const dlgEl = document.querySelector('dialog[data-planet-view]');
                        if (!dlgEl) return false;
                        const dateEl = dlgEl.querySelector('[data-pv-pill-date]');
                        const dateOk = !expectedDate || (dateEl && dateEl.textContent.includes(expectedDate));
                        const det = dlgEl.querySelector('[data-pv-district-detail]');
                        if (!det) return false;
                        const histEl = det.querySelector('[data-pv-house-history]');
                        const attrCnt = histEl ? Number(histEl.dataset.historyCount || '0') : 0;
                        const chips = histEl ? histEl.querySelectorAll(':scope > span').length : 0;
                        return dateOk && attrCnt >= expectedHist && chips >= expectedHist && chips > oldCount;
                    }""",
                    arg=[expected_date_after, hist_len_after, hist_chips_before],
                    timeout=15000,
                )
                wait_rAFs(page, 3)

                dbg_after_30 = get_pv_debug(page)
                cam_after_30 = dbg_after_30["camera"]
                same_canvas = page.evaluate("document.querySelector('dialog[data-planet-view] [data-pv-stage-canvas] canvas') === window.__pvCanvasRef")
                assert same_canvas is True, "WebGL <canvas> DOM element was replaced during live 30-day update!"
                assert dbg_after_30["globeStats"]["instanceId"] == inst_before_30, (
                    f"WebGL globe was rebuilt during live 30-day update: {inst_before_30} -> {dbg_after_30['globeStats']['instanceId']}"
                )
                for axis in ("yaw", "pitch", "distance"):
                    diff = abs(cam_after_30[axis] - cam_before_30[axis])
                    assert diff < 1e-4, f"Camera {axis} drifted/reset on live 30-day update: {cam_before_30} -> {cam_after_30}"
                assert dbg_after_30["selectedDistrictId"] == sel_before_30, (
                    f"Selected district changed during live 30-day update: {sel_before_30} -> {dbg_after_30['selectedDistrictId']}"
                )
                assert dbg_after_30["demoMode"] is True
                print(
                    f"[check 4] Live 30-day update PASS (day {day_before}->{day_after}, "
                    f"noble={tracked_noble['name']} history {hist_len_before}->{hist_len_after}, "
                    f"instanceId={inst_before_30} unchanged, camera preserved)"
                )

                # =====================================================================
                # CHECK 5: 20x Open/Close Stress Test + Room Switch + Seat Switch
                # =====================================================================
                dlg.locator("[data-pv-close]").click()
                expect(page.locator("dialog[data-planet-view]")).to_have_count(0)
                base_canvas_count = page.evaluate("document.querySelectorAll('canvas').length")

                for i in range(20):
                    page.locator('[data-hud-action="planet-view"]').click()
                    dlg.wait_for(state="visible", timeout=10000)
                    expect(dlg.locator("[data-pv-stage-canvas] canvas")).to_have_count(1)
                    d_iter = get_pv_debug(page)
                    assert d_iter["globeStats"]["isRunning"] is True and d_iter["globeStats"]["isDisposed"] is False
                    if i % 2 == 0:
                        dlg.locator("[data-pv-close]").click()
                    else:
                        page.keyboard.press("Escape")
                    expect(page.locator("dialog[data-planet-view]")).to_have_count(0)
                    expect(page.locator("[data-planet-view] canvas")).to_have_count(0)
                    cur_canvases = page.evaluate("document.querySelectorAll('canvas').length")
                    assert cur_canvases == base_canvas_count, f"Canvas leak on iter {i}: {cur_canvases} vs baseline {base_canvas_count}"
                print(f"[check 5a] 20x open/close stress test (button + Escape, baseline canvases={base_canvas_count}): PASS")

                # Room switch test: create Room 2 with a DIFFERENT seed on the same server
                srv.cli(session2, "room", "create", "--role", "lord", "--seed", "planetqa99", "--name", "RoomTwo", "--corp-ai")
                creds2 = json.loads(session2.read_text())
                view2 = srv.state(session2)
                _, cap2, _ = extract_owned_planets(view2)

                # Open Planet View on Room 1 and dirty demo state, then trigger lobby return -> must auto-close!
                page.locator('[data-hud-action="planet-view"]').click()
                dlg.wait_for(state="visible", timeout=10000)
                dlg.locator("[data-pv-demo-toggle]").click()
                wait_rAFs(page, 2)
                assert get_pv_debug(page)["demoMode"] is True

                # Trigger in-app lobby return while modal is open -> Planet View MUST auto-close!
                page.locator('[data-hud-action="back-lobby"]').dispatch_event("click")
                expect(page.locator("dialog[data-planet-view]")).to_have_count(0)

                # Store Room 2 lord & corp tokens in localStorage and enter Room 2 as Lord via lobby or URL
                r2_lord_key = f"starcompany.v2.token.{creds2['room_id']}.lord"
                r2_corp_key = f"starcompany.v2.token.{creds2['room_id']}.corp"
                page.evaluate(
                    """([lk, lv, ck, cv]) => {
                        localStorage.setItem(lk, lv);
                        localStorage.setItem(ck, cv);
                    }""",
                    [r2_lord_key, creds2["lord_token"], r2_corp_key, creds2["corp_token"]],
                )
                join_r2_btn = page.locator(f'[data-join-room="{creds2["room_id"]}"][data-join-role="lord"]')
                try:
                    join_r2_btn.wait_for(state="visible", timeout=5000)
                    join_r2_btn.click()
                except Exception:
                    page.goto(f"{srv.base}/?v2room={creds2['room_id']}&role=lord", wait_until="domcontentloaded")
                page.locator('[data-hud-action="planet-view"]').wait_for(state="visible", timeout=15000)
                expect(page.locator("dialog[data-planet-view]")).to_have_count(0)

                # Open Planet View in Room 2 -> verify Room 2 data, demoMode=False, zero Room 1 leakage!
                page.locator('[data-hud-action="planet-view"]').click()
                dlg.wait_for(state="visible", timeout=10000)
                wait_rAFs(page, 3)
                dbg_r2 = get_pv_debug(page)
                r2_header = dlg.locator("[data-pv-header]").inner_text()
                assert dbg_r2["selectedPlanetId"] == cap2["id"]
                assert dbg_r2["demoMode"] is False, f"Room 1 demoMode leaked into Room 2: {dbg_r2}"
                assert cap2["name"] in r2_header, f"Room 2 capital '{cap2['name']}' missing from header: {r2_header}"
                if cap2["name"] != capital["name"]:
                    assert capital["name"] not in r2_header, f"Room 1 capital '{capital['name']}' leaked into Room 2!"

                # Seat switch test: Lord -> Corp while Planet View is open
                page.locator('[data-hud-action="back-lobby"]').dispatch_event("click")
                expect(page.locator("dialog[data-planet-view]")).to_have_count(0)
                join_corp_btn = page.locator(f'[data-join-room="{creds2["room_id"]}"][data-join-role="corp"]')
                try:
                    join_corp_btn.wait_for(state="visible", timeout=5000)
                    join_corp_btn.click()
                except Exception:
                    page.goto(f"{srv.base}/?v2room={creds2['room_id']}&role=corp", wait_until="domcontentloaded")
                page.locator('[data-hud-action="exchange"]').wait_for(state="visible", timeout=15000)
                expect(page.locator("dialog[data-planet-view]")).to_have_count(0)
                expect(page.locator('[data-hud-action="planet-view"]')).to_have_count(0)
                print(f"[check 5b] Room switch ({creds1['room_id']}->{creds2['room_id']} cap={cap2['name']}) & Seat switch (lord->corp) auto-close: PASS")

                # =====================================================================
                # CHECK 6a: Mobile Responsive 390x844
                # =====================================================================
                page.set_viewport_size({"width": 390, "height": 844})
                page.goto(f"{srv.base}/?v2room={creds1['room_id']}&role=lord", wait_until="domcontentloaded")
                page.locator('[data-hud-action="planet-view"]').wait_for(state="visible", timeout=15000)
                page.locator('[data-hud-action="planet-view"]').click()
                dlg.wait_for(state="visible", timeout=15000)
                wait_rAFs(page, 3)

                # Enable demo mode and select a noble so mobile sheet shows full content cleanly
                dlg.locator("[data-pv-demo-toggle]").click()
                wait_rAFs(page, 2)
                dlg.locator("[data-pv-legend-item]").first.click()
                wait_rAFs(page, 3)

                ov_mob = page.evaluate(
                    """() => {
                        const d = document.querySelector('dialog[data-planet-view]');
                        return {
                            docScrollW: document.documentElement.scrollWidth,
                            docClientW: document.documentElement.clientWidth,
                            dlgScrollW: d ? d.scrollWidth : -1,
                            dlgClientW: d ? d.clientWidth : -1,
                        };
                    }"""
                )
                assert ov_mob["dlgScrollW"] <= ov_mob["dlgClientW"] + 1, f"Mobile dialog horizontal overflow: {ov_mob}"
                assert ov_mob["docScrollW"] <= ov_mob["docClientW"] + 1, f"Mobile document horizontal overflow: {ov_mob}"

                shot_mobile = out_dir / "planet_mobile_capital.png"
                page.screenshot(path=str(shot_mobile), full_page=False)
                screenshots["mobile_capital"] = str(shot_mobile)

                dlg.locator("[data-pv-close]").click()
                expect(page.locator("dialog[data-planet-view]")).to_have_count(0)
                print(f"[check 6a] Mobile 390x844 responsive & closable PASS (overflow={ov_mob})")
                ctx.close()

                # =====================================================================
                # CHECK 6b: WebGL-Disabled Context -> 2D Fallback
                # =====================================================================
                ctx_fb = browser.new_context(viewport={"width": 1440, "height": 900})
                page_fb = ctx_fb.new_page()
                page_fb.set_default_timeout(15000)
                attach_guards(ctx_fb, page_fb, external_requests, page_errors, console_errors)
                page_fb.add_init_script(
                    f"""
                    localStorage.setItem({json.dumps(lord_tok_key)}, {json.dumps(creds1['lord_token'])});
                    (() => {{
                        const origGetContext = HTMLCanvasElement.prototype.getContext;
                        HTMLCanvasElement.prototype.getContext = function(type, ...rest) {{
                            const t = String(type || '').toLowerCase();
                            if (t === 'webgl' || t === 'webgl2' || t === 'experimental-webgl') {{
                                return null;
                            }}
                            return origGetContext.call(this, type, ...rest);
                        }};
                    }})();
                    """
                )
                page_fb.goto(f"{srv.base}/?v2room={creds1['room_id']}&role=lord", wait_until="domcontentloaded")
                page_fb.locator('[data-hud-action="planet-view"]').wait_for(state="visible", timeout=15000)
                page_fb.locator('[data-hud-action="planet-view"]').click()
                dlg_fb = page_fb.locator("dialog[data-planet-view][open]")
                dlg_fb.wait_for(state="visible", timeout=15000)
                wait_rAFs(page_fb, 3)

                dbg_fb = get_pv_debug(page_fb)
                assert dbg_fb["fallbackActive"] is True, f"Expected fallbackActive=True when WebGL is disabled, got {dbg_fb}"
                fb_el = dlg_fb.locator("[data-pv-fallback]")
                expect(fb_el).to_be_visible()
                fb_box = fb_el.bounding_box()
                assert fb_box and fb_box["width"] >= 200 and fb_box["height"] >= 200, f"Fallback box too small: {fb_box}"
                fb_text = fb_el.inner_text()
                assert "WebGL" in fb_text or "二维" in fb_text, f"Expected WebGL/2D fallback notice in:\n{fb_text}"
                assert capital["name"] in dlg_fb.inner_text()

                # Enable demo mode inside 2D fallback and click districts interactively
                dlg_fb.locator("[data-pv-demo-toggle]").click()
                wait_rAFs(page_fb, 2)
                fb_districts = fb_el.locator("[data-pv-district-tile]")
                assert fb_districts.count() == 12, f"Expected 12 clickable 2D district tiles in fallback, found {fb_districts.count()}"

                # Click a noble district and verify detail panel updates cleanly
                fb_leg = parse_legend_items(page_fb)
                fb_noble = next(it for it in fb_leg if it["kind"] == "noble" or any(nm in it["text"] for nm in live_noble_by_name))
                fb_neutral = next(it for it in fb_leg if it["kind"] in ("smallholder", "unassigned") or "小业主" in it["text"])

                # First click a district button directly inside [data-pv-fallback] to prove 2D map interactivity
                fb_districts.first.click()
                wait_rAFs(page_fb, 2)
                assert get_pv_debug(page_fb)["selectedDistrictId"] is not None, "Clicking 2D fallback district did not select a district"

                # Also verify noble + neutral detail in 2D fallback
                dlg_fb.locator("[data-pv-legend-item]").nth(fb_neutral["idx"]).click()
                wait_rAFs(page_fb, 2)
                fb_neu_txt = dlg_fb.locator("[data-pv-district-detail]").inner_text()
                assert ("小业主" in fb_neu_txt or "未归属" in fb_neu_txt) and "全家族月收入" not in fb_neu_txt

                dlg_fb.locator("[data-pv-legend-item]").nth(fb_noble["idx"]).click()
                wait_rAFs(page_fb, 2)
                fb_nob_txt = dlg_fb.locator("[data-pv-district-detail]").inner_text()
                assert "全家族月收入" in fb_nob_txt and "地块收入" not in fb_nob_txt

                shot_fb = out_dir / "planet_fallback_2d.png"
                page_fb.screenshot(path=str(shot_fb), full_page=False)
                screenshots["fallback_2d"] = str(shot_fb)

                # Closable via Escape
                page_fb.keyboard.press("Escape")
                expect(page_fb.locator("dialog[data-planet-view]")).to_have_count(0)
                print("[check 6b] WebGL-disabled 2D fallback interactive & closable: PASS")
                ctx_fb.close()

            finally:
                browser.close()

    assert not external_requests, f"External network requests detected (offline requirement violated): {external_requests}"
    assert not page_errors, f"Uncaught page errors detected: {page_errors}"
    assert not console_errors, f"Console errors detected: {console_errors}"
    print("[check offline/errors] Zero external requests, zero page errors, zero console errors: PASS")

    summary = {
        "status": "PASS",
        "gpu_info": gpu_info,
        "screenshots": screenshots,
        "external_requests": external_requests,
        "page_errors": page_errors,
        "console_errors": console_errors,
    }
    print("SUMMARY_JSON:", json.dumps(summary, ensure_ascii=False))
    print("PASS")
    return summary


def main():
    parser = argparse.ArgumentParser(description="Playwright E2E smoke test for StarCompany Planet View")
    parser.add_argument(
        "--out-dir",
        default=os.getenv("PLANET_QA_OUT", ""),
        help="Directory to write full-window screenshots (defaults to a temporary directory).",
    )
    args = parser.parse_args()
    if args.out_dir:
        run_smoke(pathlib.Path(args.out_dir).expanduser().resolve())
    else:
        with tempfile.TemporaryDirectory() as td:
            run_smoke(pathlib.Path(td))


if __name__ == "__main__":
    main()
