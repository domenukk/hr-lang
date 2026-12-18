#!/usr/bin/env python3
"""End-to-end headless Chrome CDP verification for the HR-Lang browser playground."""

from __future__ import annotations

import base64
import functools
import http.server
import json
import os
import shutil
import signal
import socket
import socketserver
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import urllib.parse
import urllib.request
from pathlib import Path

sys.dont_write_bytecode = True

REPO_ROOT = Path(__file__).resolve().parent.parent
DIST_SITE = REPO_ROOT / "dist" / "site"


class _QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format: str, *args: object) -> None:
        return


class _ReusableTCPServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


class _CdpClient:
    """Minimal RFC 6455 loopback WebSocket client for Chrome DevTools Protocol."""

    def __init__(self, ws_url: str) -> None:
        parsed = urllib.parse.urlparse(ws_url)
        host = parsed.hostname or "127.0.0.1"
        port = parsed.port or 80
        path = parsed.path or "/"
        self._sock = socket.create_connection((host, port), timeout=15.0)
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        req = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        )
        self._sock.sendall(req.encode("ascii"))
        buf = b""
        while b"\r\n\r\n" not in buf:
            chunk = self._sock.recv(4096)
            if not chunk:
                raise RuntimeError("CDP handshake closed prematurely")
            buf += chunk
        header, self._rx_buf = buf.split(b"\r\n\r\n", 1)
        if b"101" not in header.splitlines()[0]:
            raise RuntimeError(f"CDP WebSocket upgrade failed: {header!r}")
        self._next_id = 0
        self.events: list[dict[str, object]] = []

    def close(self) -> None:
        self._sock.close()

    def _recv_exact(self, n: int) -> bytes:
        while len(self._rx_buf) < n:
            chunk = self._sock.recv(65536)
            if not chunk:
                raise RuntimeError("CDP socket closed while reading frame")
            self._rx_buf += chunk
        out = self._rx_buf[:n]
        self._rx_buf = self._rx_buf[n:]
        return out

    def _send_text(self, payload: str) -> None:
        raw = payload.encode("utf-8")
        mask = os.urandom(4)
        length = len(raw)
        header = bytearray([0x81])
        if length < 126:
            header.append(0x80 | length)
        elif length < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", length))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", length))
        header.extend(mask)
        masked = bytes(b ^ mask[i & 3] for i, b in enumerate(raw))
        self._sock.sendall(bytes(header) + masked)

    def _recv_frame(self) -> str:
        fragments: list[bytes] = []
        in_text = False
        while True:
            b0, b1 = self._recv_exact(2)
            fin = (b0 & 0x80) != 0
            opcode = b0 & 0x0F
            masked = (b1 & 0x80) != 0
            length = b1 & 0x7F
            if length == 126:
                (length,) = struct.unpack("!H", self._recv_exact(2))
            elif length == 127:
                (length,) = struct.unpack("!Q", self._recv_exact(8))
            mask_key = self._recv_exact(4) if masked else b""
            data = self._recv_exact(length)
            if masked:
                data = bytes(b ^ mask_key[i & 3] for i, b in enumerate(data))
            if opcode == 0x8:
                raise RuntimeError("CDP WebSocket closed by peer")
            if opcode == 0x9:
                pong = bytearray([0x8A, 0x80]) + os.urandom(4)
                self._sock.sendall(bytes(pong))
                continue
            if opcode == 0xA:
                continue
            if opcode == 0x1:
                fragments = [data]
                in_text = True
                if fin:
                    return data.decode("utf-8")
            elif opcode == 0x0 and in_text:
                fragments.append(data)
                if fin:
                    return b"".join(fragments).decode("utf-8")

    def call(self, method: str, params: dict[str, object] | None = None) -> dict[str, object]:
        self._next_id += 1
        req_id = self._next_id
        msg: dict[str, object] = {"id": req_id, "method": method}
        if params is not None:
            msg["params"] = params
        self._send_text(json.dumps(msg))
        while True:
            raw = self._recv_frame()
            obj = json.loads(raw)
            if obj.get("id") == req_id:
                if "error" in obj:
                    raise RuntimeError(f"CDP {method} failed: {obj['error']}")
                res = obj.get("result")
                return res if isinstance(res, dict) else {}
            self.events.append(obj)

    def eval_js(self, expression: str) -> object:
        res = self.call(
            "Runtime.evaluate",
            {"expression": expression, "returnByValue": True, "awaitPromise": True},
        )
        if "exceptionDetails" in res:
            raise RuntimeError(f"JS evaluation threw: {res['exceptionDetails']}")
        remote = res.get("result")
        if isinstance(remote, dict):
            return remote.get("value")
        return None


def _find_chrome() -> str | None:
    for name in ("google-chrome", "chromium", "chromium-browser"):
        found = shutil.which(name)
        if found:
            return found
    return None


def _terminate_process_group(proc: subprocess.Popen[bytes]) -> None:
    if proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    except OSError as err:
        sys.stderr.write(f"[playground_e2e] killpg(SIGTERM) note: {err}\n")
        proc.terminate()
    try:
        proc.wait(timeout=5.0)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except OSError as err:
            sys.stderr.write(f"[playground_e2e] killpg(SIGKILL) note: {err}\n")
            proc.kill()
        proc.wait(timeout=5.0)


class PlaygroundEndToEndTest(unittest.TestCase):
    def setUp(self) -> None:
        chrome = _find_chrome()
        if chrome is None:
            self.skipTest("Headless Chrome/Chromium is not installed")
        index_html = DIST_SITE / "index.html"
        if not index_html.is_file() or not (DIST_SITE / "hr_frontend.wasm").is_file():
            self.fail(f"Built site missing in {DIST_SITE}; run site/build_site.py first")

        use_http = os.environ.get("HR_PG_USE_HTTP", "1") != "0"
        if use_http:
            handler = functools.partial(_QuietHandler, directory=str(DIST_SITE))
            srv = _ReusableTCPServer(("127.0.0.1", 0), handler)
            self.addCleanup(srv.server_close)
            self.addCleanup(srv.shutdown)
            http_port = srv.server_address[1]
            threading.Thread(target=srv.serve_forever, daemon=True).start()
            target_url = f"http://127.0.0.1:{http_port}/index.html"
        else:
            target_url = index_html.as_uri()

        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            cdp_port = s.getsockname()[1]

        profile_dir = tempfile.TemporaryDirectory(
            prefix="hr_pg_cdp_",
            ignore_cleanup_errors=True,
        )
        self.addCleanup(profile_dir.cleanup)

        chrome_env = dict(os.environ)
        chrome_env["DBUS_SESSION_BUS_ADDRESS"] = "/dev/null"
        chrome_proc = subprocess.Popen(
            [
                chrome,
                "--headless=new",
                "--no-sandbox",
                "--disable-gpu",
                "--disable-dev-shm-usage",
                "--no-proxy-server",
                "--disable-background-networking",
                "--disable-extensions",
                "--no-first-run",
                "--no-default-browser-check",
                "--allow-file-access-from-files",
                f"--user-data-dir={profile_dir.name}",
                f"--remote-debugging-port={cdp_port}",
                "--remote-allow-origins=*",
                target_url,
            ],
            env=chrome_env,
            start_new_session=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        self.addCleanup(_terminate_process_group, chrome_proc)

        ws_url = self._wait_for_page_ws(cdp_port)
        self.cdp = _CdpClient(ws_url)
        self.addCleanup(self.cdp.close)
        self.cdp.call("Runtime.enable")
        self.cdp.call("Log.enable")
        self.cdp.call("Network.enable")

    def _wait_for_page_ws(self, cdp_port: int) -> str:
        deadline = time.monotonic() + 10.0
        last_err = "target not listed yet"
        while time.monotonic() < deadline:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{cdp_port}/json", timeout=1.0) as resp:
                    targets = json.loads(resp.read().decode("utf-8"))
                for t in targets:
                    if (
                        t.get("type") == "page"
                        and "index.html" in str(t.get("url", ""))
                        and "webSocketDebuggerUrl" in t
                    ):
                        return str(t["webSocketDebuggerUrl"])
            except OSError as err:
                last_err = str(err)
            time.sleep(0.1)
        self.fail(f"Timed out waiting for Chrome CDP target ({last_err})")

    def _wait_for_status(self, expected_prefix: str, timeout_s: float = 10.0) -> dict[str, object]:
        deadline = time.monotonic() + timeout_s
        last: dict[str, object] = {}
        while time.monotonic() < deadline:
            snap = self.cdp.eval_js(
                """(() => ({
                    status: document.getElementById('pg-status')?.textContent ?? '',
                    metrics: document.getElementById('pg-metrics')?.textContent ?? '',
                    output: document.getElementById('pg-output')?.textContent ?? '',
                    diags: Array.from(document.querySelectorAll('#pg-diagnostics .pg-diag-item')).map(e => e.textContent ?? ''),
                    runDisabled: document.getElementById('pg-run-btn')?.disabled ?? false,
                    stopHidden: document.getElementById('pg-stop-btn')?.hidden ?? true,
                    editor: document.getElementById('pg-editor')?.value ?? ''
                }))()"""
            )
            if isinstance(snap, dict):
                last = snap
                status = str(snap.get("status", ""))
                if status.startswith(expected_prefix) and not bool(snap.get("runDisabled", False)):
                    return snap
            time.sleep(0.05)
        self.fail(f"Timed out waiting for status {expected_prefix!r}; last snapshot: {last}")

    def _click(self, elem_id: str) -> None:
        ok = self.cdp.eval_js(
            f"""(() => {{
                const el = document.getElementById({json.dumps(elem_id)});
                if (!el) return false;
                el.click();
                return true;
            }})()"""
        )
        self.assertTrue(ok, f"Missing element #{elem_id}")

    def test_all_presets_toolbar_shortcuts_and_worker_recovery(self) -> None:
        # 1. Default preset ("Possessives & Traits") auto-compiles & runs on page load
        snap = self._wait_for_status("Verified & executed")
        shot_path = os.environ.get("HR_PG_SCREENSHOT", "")
        if shot_path:
            self.cdp.call(
                "Emulation.setDeviceMetricsOverride",
                {"width": 1280, "height": 1460, "deviceScaleFactor": 1, "mobile": False},
            )
            shot = self.cdp.call("Page.captureScreenshot", {"format": "png"})
            b64_data = str(shot.get("data", ""))
            if b64_data:
                Path(shot_path).write_bytes(base64.b64decode(b64_data))
        out = str(snap["output"])
        self.assertIn("Default bonus (10):", out)
        self.assertIn("40", out)
        self.assertIn("Custom bonus (25):", out)
        self.assertIn("55", out)
        self.assertIn("exit: 95", out)
        self.assertIn("Compile:", str(snap["metrics"]))
        self.assertEqual(
            self.cdp.eval_js("document.getElementById('pg-mascot')?.getAttribute('src') ?? ''"),
            "assets/hr_mascot_notes.svg",
        )

        # 1b. Syntax highlighting backdrop & line gutter are rendered and CSP-clean
        hl_stats = self.cdp.eval_js(
            """(() => ({
                kw: document.querySelectorAll('#pg-highlight .tok-kw').length,
                ty: document.querySelectorAll('#pg-highlight .tok-type').length,
                str: document.querySelectorAll('#pg-highlight .tok-str').length,
                cmt: document.querySelectorAll('#pg-highlight .tok-cmt').length,
                gutter: document.querySelectorAll('#pg-gutter .pg-gutter-line').length,
                inlineStyles: document.querySelectorAll('#pg-highlight [style]').length,
            }))()"""
        )
        self.assertIsInstance(hl_stats, dict)
        self.assertGreater(int(hl_stats["kw"]), 5)
        self.assertGreater(int(hl_stats["ty"]), 3)
        self.assertGreater(int(hl_stats["str"]), 0)
        self.assertGreater(int(hl_stats["cmt"]), 0)
        self.assertGreaterEqual(int(hl_stats["gutter"]), 20)
        self.assertEqual(int(hl_stats["inlineStyles"]), 0)

        # 1c. Autocomplete popup opens on typing prefix and completes on Enter, plus Ctrl+Space
        ac_res = self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                const pop = document.getElementById('pg-autocomplete');
                const orig = ed.value;
                ed.focus();
                ed.value = 'doom';
                ed.selectionStart = 4;
                ed.selectionEnd = 4;
                ed.dispatchEvent(new Event('input', { bubbles: true }));
                const openOnType = !pop.hidden;
                const firstLabel = pop.querySelector('.pg-ac-label')?.textContent ?? '';
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
                const afterEnter = ed.value;
                const closedAfter = pop.hidden;
                ed.value = '';
                ed.selectionStart = 0;
                ed.selectionEnd = 0;
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', ctrlKey: true, bubbles: true }));
                const openOnCtrlSpace = !pop.hidden && pop.querySelectorAll('.pg-ac-item').length >= 5;
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
                const closedOnEsc = pop.hidden;
                ed.value = orig;
                ed.dispatchEvent(new Event('input', { bubbles: true }));
                return { openOnType, firstLabel, afterEnter, closedAfter, openOnCtrlSpace, closedOnEsc };
            })()"""
        )
        self.assertEqual(
            ac_res,
            {
                "openOnType": True,
                "firstLabel": "doomscroll",
                "afterEnter": "doomscroll ",
                "closedAfter": True,
                "openOnCtrlSpace": True,
                "closedOnEsc": True,
            },
        )

        # 2. Every other preset tab compiles/executes cleanly
        presets = [
            ("pg-tabs-fib", "Verified & executed", ["fib(12) =", "144", "exit: 144"]),
            ("pg-tabs-match", "Verified & executed", ["Packet score:", "136", "exit: 136"]),
            ("pg-tabs-crashout", "Verified & executed", ["Acquired lease:", "7", "Releasing lease:", "exit: 70"]),
            ("pg-tabs-loops", "Verified & executed", ["Primes <= 100:", "25", "exit: 25"]),
        ]
        for tab_id, status_prefix, needles in presets:
            self._click(tab_id)
            res = self._wait_for_status(status_prefix)
            for needle in needles:
                self.assertIn(needle, str(res["output"]), f"{tab_id} missing {needle!r}")

        # 3. Borrow Checker preset rejects mutation while shared borrow `&count` is live
        self._click("pg-tabs-borrow")
        borrow_snap = self._wait_for_status("Rejected")
        self.assertIn("0 B emitted", str(borrow_snap["metrics"]))
        diags = borrow_snap.get("diags")
        self.assertTrue(isinstance(diags, list) and len(diags) >= 1, f"Expected borrow diagnostic: {borrow_snap}")
        self.assertEqual(
            self.cdp.eval_js("document.getElementById('pg-mascot')?.getAttribute('src') ?? ''"),
            "assets/hr_mascot_writeup.svg",
        )

        # 4. Insert == and Insert != toolbar buttons insert canonical operators at caret
        inserted = self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'a  b';
                ed.selectionStart = 2;
                ed.selectionEnd = 2;
                document.getElementById('pg-insert-eq').click();
                const afterEq = ed.value;
                ed.value = 'x  y';
                ed.selectionStart = 2;
                ed.selectionEnd = 2;
                document.getElementById('pg-insert-neq').click();
                return { afterEq, afterNeq: ed.value };
            })()"""
        )
        self.assertEqual(inserted, {"afterEq": "a =_= b", "afterNeq": "x !_= y"})

        # 5. Format button canonically indents unformatted HR-Lang source
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'cook main || ~> d-_-b {uwu}\\ncooked 42 >_<\\n{owo}\\nmain // >_<';
            })()"""
        )
        self._click("pg-fmt-btn")
        fmt_snap = self._wait_for_status("Formatted")
        self.assertIn("    cooked 42 >_<", str(fmt_snap["editor"]))

        # 6. Format syntax error reports line/col diagnostic cleanly without crashing
        self.cdp.eval_js("document.getElementById('pg-editor').value = 'cook broken || {uwu}'")
        self._click("pg-fmt-btn")
        fmt_err = self._wait_for_status("Format error")
        self.assertTrue(len(fmt_err.get("diags", [])) >= 1)

        # 7. Ctrl+Enter keyboard shortcut compiles and executes edited code
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'cook main || ~> d-_-b {uwu} cooked 42 >_< {owo} main // >_<';
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true }));
            })()"""
        )
        shortcut_snap = self._wait_for_status("Verified & executed")
        self.assertIn("exit: 42", str(shortcut_snap["output"]))

        # 8. Infinite loop cancellation via Stop terminates Web Worker and recovers cleanly
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'cook main || ~> d-_-b {uwu} doomscroll love {uwu} {owo} cooked 0 >_< {owo} main // >_<';
            })()"""
        )
        self._click("pg-run-btn")
        deadline = time.monotonic() + 3.0
        while time.monotonic() < deadline:
            stop_hidden = self.cdp.eval_js("document.getElementById('pg-stop-btn')?.hidden ?? true")
            if stop_hidden is False:
                break
            time.sleep(0.03)
        self._click("pg-stop-btn")
        stopped_snap = self._wait_for_status("Stopped")
        self.assertIn("Execution stopped by user", str(stopped_snap["output"]))

        # Subsequent run spawns a fresh Web Worker and executes cleanly
        self._click("pg-tabs-structs")
        recovered = self._wait_for_status("Verified & executed")
        self.assertIn("exit: 95", str(recovered["output"]))

        # 9. Hero quick-try snippet is syntax-highlighted, editable, and runnable
        deadline = time.monotonic() + 10.0
        hero_state = {}
        while time.monotonic() < deadline:
            hero_state = self.cdp.eval_js(
                """(() => {
                    const ed = document.getElementById('hero-editor');
                    return {
                        status: document.getElementById('hero-status')?.textContent ?? '',
                        ok: document.getElementById('hero-status')?.classList.contains('is-ok') ?? false,
                        output: document.getElementById('hero-output')?.textContent ?? '',
                        kwCount: document.querySelectorAll('#hero-highlight .tok-kw').length,
                        possCount: document.querySelectorAll('#hero-highlight .tok-poss').length,
                        inlineStyles: document.querySelectorAll('#hero-highlight [style]').length,
                        scrollH: ed?.scrollHeight ?? 0,
                        clientH: ed?.clientHeight ?? 0,
                    };
                })()"""
            )
            if isinstance(hero_state, dict) and hero_state.get("ok") is True:
                break
            time.sleep(0.05)
        self.assertTrue(hero_state.get("ok"), f"Hero snippet did not auto-run cleanly: {hero_state}")
        self.assertIn("40", str(hero_state.get("output")))
        self.assertIn("55", str(hero_state.get("output")))
        self.assertGreaterEqual(int(hero_state.get("kwCount", 0)), 8)
        self.assertGreaterEqual(int(hero_state.get("possCount", 0)), 3)
        self.assertEqual(int(hero_state.get("inlineStyles", -1)), 0)
        self.assertLessEqual(
            int(hero_state.get("scrollH", 999)),
            int(hero_state.get("clientH", 0)),
            f"Default hero snippet should not overflow vertically: {hero_state}",
        )

        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('hero-editor');
                ed.value = ed.value.replace('shipped: 6', 'shipped: 10');
                ed.dispatchEvent(new Event('input', { bubbles: true }));
                document.getElementById('hero-run-btn').click();
            })()"""
        )
        deadline = time.monotonic() + 10.0
        edited_out = ""
        while time.monotonic() < deadline:
            edited_out = str(self.cdp.eval_js("document.getElementById('hero-output')?.textContent ?? ''"))
            if "60" in edited_out and "75" in edited_out:
                break
            time.sleep(0.05)
        self.assertIn("60", edited_out)
        self.assertIn("75", edited_out)

        # 9b. Hero Ctrl+Space autocomplete stays unclipped inside hero pane, accepts Tab, and closes on Escape
        hero_ac = self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('hero-editor');
                const pane = ed.closest('.hero-editor-pane');
                const popup = document.getElementById('hero-autocomplete');
                const orig = ed.value;
                ed.focus();
                ed.value = orig + '\\n';
                ed.selectionStart = ed.value.length;
                ed.selectionEnd = ed.value.length;
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', ctrlKey: true, bubbles: true }));
                const pr = pane.getBoundingClientRect();
                const full = popup.getBoundingClientRect();
                const fullCount = popup.querySelectorAll('.pg-ac-item').length;
                const fullFits = !popup.hidden && full.bottom <= pr.bottom + 0.5 && full.right <= pr.right + 0.5;
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
                const closedOnEsc = popup.hidden;
                ed.value = orig + '\\ndr';
                ed.selectionStart = ed.value.length;
                ed.selectionEnd = ed.value.length;
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', ctrlKey: true, bubbles: true }));
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
                const accepted = ed.value.endsWith('\\ndrip ');
                const closedOnTab = popup.hidden;
                ed.value = orig;
                ed.dispatchEvent(new Event('input', { bubbles: true }));
                return { fullCount, fullFits, closedOnEsc, accepted, closedOnTab };
            })()"""
        )
        self.assertEqual(
            hero_ac,
            {"fullCount": 10, "fullFits": True, "closedOnEsc": True, "accepted": True, "closedOnTab": True},
        )

        # 9c. Hero compile error sets error-line marker in #hero-gutter, and Ctrl+Enter clears it
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('hero-editor');
                ed.value = 'fr d-_-b a ~> 1 >_<\\nfr &d-_-b r ~> &a >_<\\na ~> 2 >_<\\nngl *r >_<';
                ed.dispatchEvent(new Event('input', { bubbles: true }));
                document.getElementById('hero-run-btn').click();
            })()"""
        )
        deadline = time.monotonic() + 10.0
        hero_err: dict[str, object] = {}
        while time.monotonic() < deadline:
            snap = self.cdp.eval_js(
                """(() => ({
                    isErr: document.getElementById('hero-status')?.classList.contains('is-err') ?? false,
                    errLines: Array.from(document.querySelectorAll('#hero-gutter .pg-gutter-line.is-err')).map(e => e.textContent),
                }))()"""
            )
            if isinstance(snap, dict) and snap.get("isErr") is True:
                hero_err = snap
                break
            time.sleep(0.05)
        self.assertEqual(hero_err, {"isErr": True, "errLines": ["3"]})

        # 9d. Hero Ctrl+Enter executes edited code and Full Playground » hands it off cleanly
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('hero-editor');
                ed.value = 'cook main || ~> d-_-b {uwu}\\n    ngl 12345 >_<\\n    cooked 77 >_<\\n{owo}\\nmain // >_<';
                ed.dispatchEvent(new Event('input', { bubbles: true }));
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true }));
            })()"""
        )
        deadline = time.monotonic() + 10.0
        hero_ctrl_out = ""
        while time.monotonic() < deadline:
            hero_ctrl_out = str(self.cdp.eval_js("document.getElementById('hero-output')?.textContent ?? ''"))
            if "12345" in hero_ctrl_out:
                break
            time.sleep(0.05)
        self.assertIn("12345", hero_ctrl_out)
        self.assertEqual(
            self.cdp.eval_js("document.querySelectorAll('#hero-gutter .pg-gutter-line.is-err').length"),
            0,
        )

        self._click("hero-open-pg-btn")
        handoff_snap = self._wait_for_status("Verified & executed")
        self.assertIn("ngl 12345 >_<", str(handoff_snap["editor"]))
        self.assertIn("12345", str(handoff_snap["output"]))
        self.assertIn("exit: 77", str(handoff_snap["output"]))

        # 9e. Triggering hero Run during an in-flight playground loop does not leave pg-run-btn disabled
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'cook main || ~> d-_-b {uwu} doomscroll love {uwu} {owo} cooked 0 >_< {owo} main // >_<';
            })()"""
        )
        self._click("pg-run-btn")
        deadline = time.monotonic() + 3.0
        while time.monotonic() < deadline:
            if self.cdp.eval_js("document.getElementById('pg-stop-btn')?.hidden ?? true") is False:
                break
            time.sleep(0.03)
        self._click("hero-run-btn")
        deadline = time.monotonic() + 10.0
        ui_state: dict[str, object] = {}
        while time.monotonic() < deadline:
            snap = self.cdp.eval_js(
                """(() => ({
                    pgRunDisabled: document.getElementById('pg-run-btn')?.disabled ?? true,
                    pgStopHidden: document.getElementById('pg-stop-btn')?.hidden ?? false,
                    heroOk: document.getElementById('hero-status')?.classList.contains('is-ok') ?? false,
                    heroRunDisabled: document.getElementById('hero-run-btn')?.disabled ?? true,
                }))()"""
            )
            if (
                isinstance(snap, dict)
                and snap.get("heroOk") is True
                and snap.get("heroRunDisabled") is False
                and snap.get("pgRunDisabled") is False
                and snap.get("pgStopHidden") is True
            ):
                ui_state = snap
                break
            time.sleep(0.05)
        self.assertEqual(
            ui_state,
            {"pgRunDisabled": False, "pgStopHidden": True, "heroOk": True, "heroRunDisabled": False},
        )

        # 10. Visible HR-OS thumbnail strip + sidebar thumbnails + Showcase & Install tabs
        thumb_info = self.cdp.eval_js(
            """(() => {
                const imgs = Array.from(document.querySelectorAll('#os-thumb-grid img, .side-os-thumbs img'));
                return {
                    count: imgs.length,
                    loaded: imgs.filter((im) => im.complete && im.naturalWidth > 0).length,
                };
            })()"""
        )
        self.assertEqual(thumb_info, {"count": 6, "loaded": 6})
        self.cdp.eval_js("document.querySelector('#os-thumb-grid [data-slide-id=\"doom\"]')?.click()")
        doom_src = self.cdp.eval_js("document.getElementById('os-slide-img')?.getAttribute('src') ?? ''")
        self.assertEqual(doom_src, "assets/09_qemu_hr_doom.gif")
        self._click("install-tabs-cargo")
        cargo_snip = self.cdp.eval_js("document.getElementById('install-code')?.textContent ?? ''")
        self.assertIn("cargo install hr-lang", str(cargo_snip))

        # 11. Shareable #code= permalink, Wasm bool/char printing, and clickable diagnostics with hints
        bool_src = "cook main || {uwu}\n    ngl love >_<\n    ngl nah >_<\n    ngl 'A' >_<\n{owo}\nmain // >_<\n"
        self.cdp.eval_js(
            f"""(() => {{
                const ed = document.getElementById('pg-editor');
                ed.value = {json.dumps(bool_src)};
                ed.dispatchEvent(new Event('input'));
            }})()"""
        )
        self._click("pg-run-btn")
        bool_snap = self._wait_for_status("Verified & executed")
        bool_out = str(bool_snap["output"])
        self.assertIn("love\nnah\nA", bool_out)

        self._click("pg-share-btn")
        share_hash = str(self.cdp.eval_js("window.location.hash"))
        self.assertTrue(share_hash.startswith("#code="), f"Expected #code= hash, got {share_hash!r}")

        bad_hint_src = "cook main || {uwu}\n    fr d-_-b x ~> 1\n{owo}\n"
        self.cdp.eval_js(
            f"""(() => {{
                const ed = document.getElementById('pg-editor');
                ed.value = {json.dumps(bad_hint_src)};
                ed.dispatchEvent(new Event('input'));
            }})()"""
        )
        self._click("pg-run-btn")
        self._wait_for_status("Rejected (parser)")
        diag_hint = str(self.cdp.eval_js("document.querySelector('#pg-diagnostics .pg-diag-hint')?.textContent ?? ''"))
        self.assertTrue(diag_hint.startswith("Hint:"), f"Expected compiler hint in diagnostic, got {diag_hint!r}")
        self.cdp.eval_js("document.querySelector('#pg-diagnostics .pg-diag-item')?.click()")
        caret_pos = int(self.cdp.eval_js("document.getElementById('pg-editor')?.selectionStart ?? 0"))
        self.assertGreater(caret_pos, 0, "Clicking diagnostic should jump editor caret to error line")

        # 12. Responsive layout & zero horizontal overflow across desktop, tablet, and mobile viewports
        for width, height, mobile, exp_os_cols, exp_pg_cols in (
            (1200, 630, False, 4, 2),
            (768, 1024, True, 2, 1),
            (390, 844, True, 2, 1),
            (360, 800, True, 2, 1),
        ):
            self.cdp.call(
                "Emulation.setDeviceMetricsOverride",
                {"width": width, "height": height, "deviceScaleFactor": 1, "mobile": mobile},
            )
            layout = self.cdp.eval_js(
                """(() => {
                    const copyBtn = document.getElementById('install-copy-btn')?.getBoundingClientRect();
                    const copyPre = document.querySelector('#install-panel pre')?.getBoundingClientRect();
                    const copyOverlaps = Boolean(
                        copyBtn && copyPre &&
                        copyBtn.bottom > copyPre.top && copyBtn.top < copyPre.bottom &&
                        copyBtn.left < copyPre.right && copyBtn.right > copyPre.left
                    );
                    const tabHeights = Array.from(document.querySelectorAll('.tab-bar'))
                        .map((el) => Math.round(el.getBoundingClientRect().height));
                    const minBtnH = Math.min(
                        ...Array.from(document.querySelectorAll('.nav-links a, .hero-actions a, #pg-run-btn, #hero-run-btn, .tab-btn'))
                            .map((el) => Math.round(el.getBoundingClientRect().height))
                    );
                    return {
                        scrollW: document.documentElement.scrollWidth,
                        clientW: document.documentElement.clientWidth,
                        osCols: getComputedStyle(document.getElementById('os-thumb-grid')).gridTemplateColumns.split(' ').filter(Boolean).length,
                        pgCols: getComputedStyle(document.querySelector('.pg-grid')).gridTemplateColumns.split(' ').filter(Boolean).length,
                        copyOverlaps,
                        tabHeights,
                        minBtnH,
                    };
                })()"""
            )
            self.assertIsInstance(layout, dict)
            self.assertLessEqual(
                int(layout["scrollW"]),
                int(layout["clientW"]),
                f"Horizontal overflow at {width}x{height}: {layout}",
            )
            self.assertEqual(layout["osCols"], exp_os_cols, f"os-thumb-grid cols at {width}x{height}")
            self.assertEqual(layout["pgCols"], exp_pg_cols, f"pg-grid cols at {width}x{height}")
            if mobile:
                self.assertFalse(layout["copyOverlaps"], f"Copy button overlaps <pre> at {width}x{height}")
                self.assertTrue(
                    all(int(h) <= 44 for h in layout["tabHeights"]),
                    f"Tab bar wrapped onto multiple rows at {width}x{height}: {layout['tabHeights']}",
                )
                self.assertGreaterEqual(
                    int(layout["minBtnH"]),
                    36,
                    f"Touch target below 36px at {width}x{height}: {layout['minBtnH']}",
                )

        bad_events = [
            ev
            for ev in self.cdp.events
            if ev.get("method") == "Runtime.exceptionThrown"
            or (
                ev.get("method") == "Runtime.consoleAPICalled"
                and isinstance(ev.get("params"), dict)
                and ev["params"].get("type") == "error"
            )
            or (
                ev.get("method") == "Log.entryAdded"
                and isinstance(ev.get("params"), dict)
                and isinstance(ev["params"].get("entry"), dict)
                and ev["params"]["entry"].get("level") == "error"
            )
            or (
                ev.get("method") == "Network.responseReceived"
                and isinstance(ev.get("params"), dict)
                and isinstance(ev["params"].get("response"), dict)
                and int(ev["params"]["response"].get("status", 200)) >= 400
            )
            or ev.get("method") == "Network.loadingFailed"
        ]
        self.assertEqual(bad_events, [], f"Browser emitted console/page/network errors: {bad_events}")


if __name__ == "__main__":
    unittest.main()
