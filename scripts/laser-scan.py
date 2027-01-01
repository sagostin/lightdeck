#!/usr/bin/env python3
"""Photograph a laser's patterns with a webcam, to catalogue them.

  python3 scripts/laser-scan.py cameras
  python3 scripts/laser-scan.py scan  SHOW.lightdeck [--values 0-255] [--set p1_gallery=244]
  python3 scripts/laser-scan.py apply laser-scans/FOLDER SHOW.lightdeck

`scan` steps one channel through its values, and saves a photo of each, numbered contact
sheets (sheet-01.jpg...) and measurements (results.json). Someone (or an AI client) then looks
at the sheets and writes notes.json in the same folder:

  [{"value": 21, "label": "Line", "tags": ["chill"], "rating": 4}, ...]

`motion` holds one pattern and tests the channels that move it, as rows of photos over time.
`apply` turns the notes into a .lightdeck-fixture file to import on Fixture types (Merge), or
with --direct puts them in the show itself, after keeping a copy. `aim` takes one test photo.

Point the laser at a blank wall and the camera at the same wall, from beside or behind the
laser. A beam into the lens can destroy the camera. LightDeck must be closed, or both
would send to the node. Needs ffmpeg; no Python packages.
"""
import argparse, json, re, shutil, signal, socket, subprocess, sys, threading, time
from collections import deque
from datetime import datetime
from pathlib import Path

W, H = 640, 360          # photo size
SHEET_COLS, SHEET_ROWS = 5, 4
FPS = 15
FONT = {  # 3x5, one octal digit per row
    "0": "75557", "1": "26227", "2": "71747", "3": "71717", "4": "55711",
    "5": "74717", "6": "74757", "7": "71111", "8": "75757", "9": "75717",
}


# ---------- Art-Net ----------

class Node:
    """Sends one universe 40 times a second until closed, then sends it dark."""

    def __init__(self, ip, port_address, port=6454):
        self.addr, self.pa = (ip, port), port_address
        self.data = bytearray(512)
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.seq, self.error = 0, None
        self.lock, self.stop = threading.Lock(), threading.Event()
        self.thread = threading.Thread(target=self._run, daemon=True)

    def start(self):
        self.send()  # raises here if the node can't be reached at all
        self.thread.start()

    def send(self):
        with self.lock:
            self.seq = self.seq % 255 + 1
            head = b"Art-Net\0" + bytes([0, 0x50, 0, 14, self.seq, 0, self.pa & 255, self.pa >> 8 & 127, 2, 0])
            self.sock.sendto(head + bytes(self.data), self.addr)

    def _run(self):
        while not self.stop.wait(0.025):
            try:
                self.send()
                self.error = None
            except OSError as e:
                self.error = e

    def set(self, values):
        with self.lock:
            for address, v in values.items():
                self.data[address - 1] = v

    def close(self):
        self.stop.set()
        if self.thread.is_alive():
            self.thread.join(1)
        with self.lock:
            self.data[:] = bytes(512)
        for _ in range(20):  # UDP can drop packets, and nodes hold the last one they got
            try:
                self.send()
            except OSError:
                pass
            time.sleep(0.025)


# ---------- camera ----------

class Camera:
    """The camera's latest frames, as raw RGB, read from ffmpeg."""

    def __init__(self, source):
        self.proc = subprocess.Popen(
            ["ffmpeg", "-hide_banner", "-loglevel", "error", "-nostdin", *source,
             "-vf", f"fps={FPS},scale={W}:{H}:force_original_aspect_ratio=decrease,pad={W}:{H}:(ow-iw)/2:(oh-ih)/2",
             "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.frames, self.err, self.new = deque(maxlen=FPS * 4), deque(maxlen=8), threading.Condition()
        threading.Thread(target=self._read, daemon=True).start()
        threading.Thread(target=lambda: [self.err.append(l.decode(errors="replace").strip()) for l in self.proc.stderr], daemon=True).start()

    def _read(self):
        while len(f := self.proc.stdout.read(W * H * 3)) == W * H * 3:
            with self.new:
                self.frames.append((time.monotonic(), f))
                self.new.notify_all()

    def take(self, seconds, timeout=10.0, check=None):
        """The frames captured over the next `seconds`. `check` sees each one as it arrives and can raise to stop."""
        start, got, last = time.monotonic(), [], 0.0
        with self.new:
            while True:
                new = [(t, f) for t, f in self.frames if t > max(start, last)]
                got += new
                last = got[-1][0] if got else last
                for _, f in new if check else ():
                    check(f)
                if got and time.monotonic() >= start + seconds:
                    return [f for _, f in got]
                if time.monotonic() > start + seconds + timeout:
                    raise RuntimeError("No picture from the camera. " + (" ".join(self.err) or "Check that this terminal is allowed in System Settings > Privacy & Security > Camera."))
                self.new.wait(0.1)

    def close(self):
        self.proc.terminate()
        try:
            self.proc.wait(2)
        except subprocess.TimeoutExpired:  # it hangs when macOS refuses the camera
            self.proc.kill()


def cameras():
    out = subprocess.run(["ffmpeg", "-hide_banner", "-f", "avfoundation", "-list_devices", "true", "-i", ""], capture_output=True, text=True).stderr
    names = re.findall(r"\] \[\d+\] (.+)", out.split("audio devices")[0])
    return [n for n in (re.sub(r"\s+\[uid:.*", "", n) for n in names) if not n.startswith("Capture screen")]


# ---------- pictures ----------

def blend(frames):
    """Brightest value of each pixel: a laser draws a shape over several frames."""
    out = frames[0]
    for f in frames[1:]:
        out = bytes(map(max, out, f))
    return out


def shrink(img, w, h, n):
    """n x n blocks to their brightest value, so thin lines survive."""
    rows = []
    for y in range(0, h - h % n, n):
        row = blend([img[(y + k) * w * 3:(y + k + 1) * w * 3] for k in range(n)])
        chans = [blend([row[c + 3 * k::3 * n] for k in range(n)]) for c in range(3)]
        rows.append(bytes(v for px in zip(*chans) for v in px))
    return b"".join(rows)


def save(img, w, h, path):
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-i", "-", "-q:v", "3", str(path)], input=img, check=True)


def load(path, w, h):
    return subprocess.run(["ffmpeg", "-loglevel", "error", "-i", str(path), "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-"], capture_output=True, check=True).stdout


def sheet(tiles, path):
    """tiles: [(number, photo path)] as a grid, each with its value in the corner."""
    tw, th = W // 2, H // 2
    sw = tw * SHEET_COLS
    canvas = bytearray(sw * th * ((len(tiles) - 1) // SHEET_COLS + 1) * 3)
    for i, (number, photo) in enumerate(tiles):
        img = bytearray(shrink(load(photo, W, H), W, H, 2))
        s = 5
        for y in range(7 * s):  # black label with white digits
            for x in range((4 * len(str(number)) + 1) * s):
                cx, cy = x // s - 1, y // s - 1
                on = cx >= 0 and 0 <= cy < 5 and cx % 4 < 3 and int(FONT[str(number)[cx // 4]][cy]) >> (2 - cx % 4) & 1
                img[(y * tw + x) * 3:(y * tw + x) * 3 + 3] = bytes([255 if on else 0] * 3)
        for x in range(tw):
            img[x * 3:x * 3 + 3] = b"\x50\x50\x50"
        for y in range(th):
            img[y * tw * 3:y * tw * 3 + 3] = b"\x50\x50\x50"
            at = ((i // SHEET_COLS * th + y) * sw + i % SHEET_COLS * tw) * 3
            canvas[at:at + tw * 3] = img[y * tw * 3:(y + 1) * tw * 3]
    save(bytes(canvas), sw, len(canvas) // 3 // sw, path)


GW, GH = W // 4, H // 4


def lit(img, background):
    """Grid cells the laser lights (small RGB images), compared with the laser off."""
    d = [max(img[i] - background[i], img[i + 1] - background[i + 1], img[i + 2] - background[i + 2]) for i in range(0, len(img), 3)]
    return {i for i, v in enumerate(d) if v > 45}


def overlap(a, b):
    return len(a & b) / len(a | b) if a | b else 1.0


def shapes(cells):
    """How many separate shapes the lit cells form."""
    left, n = set(cells), 0
    while left:
        todo, size = [left.pop()], 1
        while todo:
            c = todo.pop()
            for near in (c - GW - 1, c - GW, c - GW + 1, c - 1, c + 1, c + GW - 1, c + GW, c + GW + 1):
                if near in left and abs(near % GW - c % GW) <= 1:
                    left.remove(near); todo.append(near); size += 1
        n += size >= 3
    return n


def bright(img, background):
    """Cells the beam itself hits, without the glow around it."""
    out = set()
    for i in range(0, len(img), 3):
        v = max(img[i:i + 3])
        if v > 140 and v - max(background[i:i + 3]) > 80:
            out.add(i // 3)
    return out


def near_lights(background, below, reach=3):
    """Cells on or beside lit equipment in the picture's lowest part (from `below`, 0 to 1), where a glint isn't the beam."""
    on = [i // 3 for i in range(0, len(background), 3) if max(background[i:i + 3]) > 90 and i // 3 // GW >= below * GH]
    return {y * GW + x for c in on for y in range(max(0, c // GW - reach), min(GH, c // GW + reach + 1)) for x in range(max(0, c % GW - reach), min(GW, c % GW + reach + 1))}


def known_area(folder):
    """Everywhere an earlier scan put light, with a small margin."""
    photos = sorted(Path(folder).glob("[0-9][0-9][0-9].jpg"))
    if not photos:
        raise SystemExit(f"No photos in {folder}.")
    top = subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "image2pipe", "-c:v", "mjpeg", "-i", "-", "-vf", f"scale={W}:{H},lagfun=decay=1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
                         input=b"".join(f.read_bytes() for f in photos), capture_output=True, check=True).stdout[-W * H * 3:]
    small = shrink(top, W, H, 4)
    dark = Path(folder) / "background.jpg"
    hit = bright(small, shrink(load(dark, W, H), W, H, 4) if dark.exists() else bytes(len(small)))
    area = {y * GW + x for c in hit for y in range(max(0, c // GW - 2), min(GH, c // GW + 3)) for x in range(max(0, c % GW - 2), min(GW, c % GW + 3))}
    # what's inside an outline counts too: whatever can't be reached from the picture's edge
    seen = {c for c in range(GW * GH) if (c % GW in (0, GW - 1) or c // GW in (0, GH - 1)) and c not in area}
    todo = list(seen)
    while todo:
        c = todo.pop()
        for near in (c - 1, c + 1, c - GW, c + GW):
            if 0 <= near < GW * GH and near not in area and near not in seen:
                seen.add(near); todo.append(near)
    return set(range(GW * GH)) - seen


def movement(samples, background, ignore=frozenset()):
    """Where the shape is and how big, at each moment: [x, y, width, height] as parts of the picture."""
    path = []
    for s in samples:
        cells = bright(shrink(s, W, H, 4), background) - ignore
        if len(cells) < 3:
            path.append(None)
            continue
        xs, ys = [c % GW for c in cells], [c // GW for c in cells]
        path.append([round(v, 3) for v in ((min(xs) + max(xs) + 1) / 2 / GW, (min(ys) + max(ys) + 1) / 2 / GH, (max(xs) - min(xs) + 1) / GW, (max(ys) - min(ys) + 1) / GH)])
    return path


def colours(img, cells):
    names = {(1, 0, 0): "red", (0, 1, 0): "green", (0, 0, 1): "blue", (1, 1, 0): "yellow", (0, 1, 1): "cyan", (1, 0, 1): "purple", (1, 1, 1): "white"}
    count = {}
    for c in cells:
        px = img[c * 3:c * 3 + 3]
        name = names[tuple(int(v > max(px) * 0.6) for v in px)]
        count[name] = count.get(name, 0) + 1
    return [n for n, k in sorted(count.items(), key=lambda x: -x[1]) if k >= len(cells) * 0.1]


def measure(photo, frames, background):
    small = shrink(photo, W, H, 4)
    cells = lit(small, background)
    if len(cells) < 4:
        return {"blank": True}, cells
    xs, ys = [c % GW for c in cells], [c // GW for c in cells]
    looks = [lit(shrink(f, W, H, 4), background) for f in frames[::max(1, len(frames) // 5)]]
    steady = [overlap(a, b) for a, b in zip(looks, looks[1:])]
    return {
        "blank": False,
        "box": [round(v, 3) for v in (min(xs) / GW, min(ys) / GH, (max(xs) + 1) / GW, (max(ys) + 1) / GH)],
        "lit": round(len(cells) / (GW * GH), 4),
        "shapes": shapes(cells),
        "colours": colours(small, cells),
        "moving": bool(steady) and sum(steady) / len(steady) < 0.5,
    }, cells


# ---------- commands ----------

def numbers(text):
    out = []
    for part in text.split(","):
        a, _, b = part.partition("-")
        out += range(int(a), int(b or a) + 1)
    if any(v < 0 or v > 255 for v in out):
        raise SystemExit("Values go from 0 to 255.")
    return out


def find_laser(show, name=None):
    profiles = {p["id"]: p for p in show["profiles"]}
    for f in show["fixtures"]:
        p = profiles.get(f["profile_id"])
        if p and (f["name"] == name or f["id"] == name if name else p["kind"] == "laser"):
            return f, p
    raise SystemExit(f"No fixture called {name}." if name else "There's no laser patched in this show.")


def allowed(channel, limit, v):
    """Whether the show lets this channel be v: no blocked ranges, inside its limits."""
    if any(c["min"] <= v <= c["max"] and "blocked" in c["tags"] for c in channel["capabilities"]):
        return False
    if any(n["value"] == v and "blocked" in n["tags"] for n in channel["values"]):
        return False
    if limit.get("lock") is not None:
        return v == limit["lock"]
    lo, hi = sorted(limit.get("range") or (0, 255))
    return lo <= v <= hi


def scan(a, camera=None, confirm=input, port=6454):
    """Returns why it ended: "Done" if it got through everything."""
    motion = getattr(a, "motion", False)
    area = known_area(a.stay_in) if a.stay_in else None
    show = json.loads(Path(a.show).read_text())
    show = show.get("show", show)
    fx, p = find_laser(show, a.fixture)
    mode = next(m for m in p["modes"] if m["name"] == fx["mode"])
    channels = {c["key"]: c for c in p["channels"] if c["key"] in mode["channels"]}
    address = lambda key: fx["address"] + mode["channels"].index(key)
    limit = lambda key: fx["limits"].get(key, {})
    out_ = next((o for o in show["outputs"] if o["id"] == fx["output_id"]), None) or sys.exit("The laser has no Art-Net output.")

    fixed = {k: channels[k]["default"] for k in channels}
    fixed.update({k: l["lock"] for k, l in fx["limits"].items() if k in channels and l.get("lock") is not None})
    if a.on:
        fixed.update(parse_sets(a.on))
    fixed.update(parse_sets(a.set))
    for k, v in fixed.items():
        if k not in channels:
            raise SystemExit(f"No channel called {k}. This laser has: {', '.join(channels)}")
        if not allowed(channels[k], limit(k), v):
            if k in parse_sets(a.set) or k in parse_sets(a.on):
                raise SystemExit(f"{k}={v} is blocked or outside its limits in this show.")
            lo, hi = sorted(limit(k).get("range") or (0, 255))
            fixed[k] = next((x for x in range(lo, hi + 1) if allowed(channels[k], limit(k), x)), lo)
    if a.channel not in channels:
        raise SystemExit(f"No channel called {a.channel}. This laser has: {', '.join(channels)}")
    todo = [v for v in numbers(a.values) if allowed(channels[a.channel], limit(a.channel), v)]
    if not todo:
        raise SystemExit("The show doesn't allow any of those values.")

    folder = Path(a.out) if a.out else Path("laser-scans") / datetime.now().strftime("%Y-%m-%d-%H%M%S")
    results = {"fixture": fx["id"], "profile": p["id"], "channel": a.channel, "settings": {k: v for k, v in parse_sets(a.set).items()}, "patterns": []}
    if (folder / "results.json").exists():
        old = json.loads((folder / "results.json").read_text())
        if any(old[k] != results[k] for k in ("profile", "channel", "settings")):
            raise SystemExit(f"{folder} holds a scan with other settings. Use another --out.")
        results = old
        done = {r["value"] for r in old["patterns"]}
        todo = [v for v in todo if v not in done]
        if not todo:
            print(f"{folder} is already done.")
            return "Done"

    if camera is None and app_open():
        raise SystemExit("LightDeck is open, and both would send to the node. Quit LightDeck (Cmd+Q), then run this again.")

    minutes = len(todo) * (a.settle + a.watch + 0.6) / 60
    print(f"""
{fx['name']} at address {fx['address']} on {out_['ip']}: {a.channel} {todo[0]} to {todo[-1]}, {len(todo)} values, about {minutes:.0f} min.

Before the laser comes on:
  - It points at a blank wall, and nobody can walk through the beam.
  - The camera is beside or behind it, looking at the wall. The beam can't reach the lens.
  - Nothing shiny (mirror, TV, glass) is in the way.
  - You can reach the laser's own power switch or key.
Ctrl+C turns the laser off and keeps what's done so far.
""")
    if confirm("Type yes to start: ").strip().lower() != "yes":
        raise SystemExit("Not started.")

    folder.mkdir(parents=True, exist_ok=True)
    node, cam, cells = Node(out_["ip"], out_["net"] << 8 | out_["subnet"] << 4 | out_["universe"], port), None, {}
    stopped = "Done"
    for s in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(s, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))
    try:
        # everything off first, for a picture of the wall without the laser
        node.start()
        cam = camera() if camera else Camera(camera_source(a))
        cam.take(2.0, timeout=30)  # (macOS may be asking for camera access)
        dark = blend(cam.take(1.0))
        save(dark, W, H, folder / "background.jpg")
        background = shrink(dark, W, H, 4)
        lights, out_of_area = near_lights(background, getattr(a, "equipment_below", 1.0)), [0]

        def watch(frame):
            """Stops within two frames of light landing somewhere new."""
            out_of_area[0] = out_of_area[0] + 1 if len(bright(shrink(frame, W, H, 4), background) - area - lights) >= 3 else 0
            if out_of_area[0] >= 2:
                save(frame, W, H, folder / "stopped.jpg")
                raise RuntimeError(f"{a.channel} {v} put light outside the area already tested (see stopped.jpg)")

        check = {"check": watch} if area is not None else {}
        for i, v in enumerate(todo):
            node.set({address(k): x for k, x in {**fixed, a.channel: v}.items()})
            if i == 0:
                time.sleep(a.settle + 1.5)  # the first one also waits for the laser and exposure
            else:
                cam.take(a.settle, **check)
            frames = cam.take(a.watch, **check)
            if node.error:
                raise RuntimeError(f"Can't reach the node: {node.error}")
            photo = blend(frames)
            save(photo, W, H, folder / f"{v:03}.jpg")
            save(frames[len(frames) // 2], W, H, folder / f"{v:03}-frame.jpg")
            m, cells[v] = measure(photo, frames, background)
            if motion:
                step = max(1, len(frames) // SHEET_COLS)
                samples = [blend(frames[k * step:k * step + 2] or frames[-1:]) for k in range(SHEET_COLS)]
                for k, s in enumerate(samples):
                    save(s, W, H, folder / f"{v:03}-t{k}.jpg")
                m["path"] = movement(samples, background, lights)
            same = next((o for o in cells if o != v and not m["blank"] and overlap(cells[o], cells[v]) > 0.85), None)
            results["patterns"].append({"value": v, **m, **({"looks_like": same} if same is not None else {})})
            (folder / "results.json").write_text(json.dumps(results, indent=1))
            note = "nothing visible" if m["blank"] else f"{m['shapes']} shape(s), {'/'.join(m['colours'])}{', moving' if m['moving'] else ''}{f', like {same}' if same is not None else ''}"
            print(f"  {i + 1}/{len(todo)}  value {v}: {note}", flush=True)
    except KeyboardInterrupt:
        stopped = "Stopped"
    except (RuntimeError, OSError) as e:
        stopped = f"Stopped: {e}"
    finally:
        signal.signal(signal.SIGINT, signal.SIG_IGN)  # a second Ctrl+C mustn't cut this short
        node.close()  # laser off, however this ended
        if cam:
            cam.close()
        signal.signal(signal.SIGINT, signal.default_int_handler)
    print("Laser off.")

    pats = sorted(results["patterns"], key=lambda r: r["value"])
    if pats:
        seen = [r for r in pats if not r["blank"]]
        if seen:  # size compared with the area all the patterns cover
            box = lambda b: (b[2] - b[0]) * (b[3] - b[1])
            u = [f(r["box"][k] for r in seen) for k, f in enumerate((min, min, max, max))]
            for r in seen:
                r["size"] = round(box(r["box"]) / box(u), 2)
        results["patterns"] = pats
        (folder / "results.json").write_text(json.dumps(results, indent=1))
        n = SHEET_COLS * SHEET_ROWS
        show_ = seen or pats
        if motion:  # a row for each value, left to right over time
            for i in range(0, len(pats), 8):
                sheet([(r["value"], folder / f"{r['value']:03}-t{k}.jpg") for r in pats[i:i + 8] for k in range(SHEET_COLS)], folder / f"motion-{i // 8 + 1:02}.jpg")
        for i in range(0, 0 if motion else len(show_), n):
            sheet([(r["value"], folder / f"{r['value']:03}.jpg") for r in show_[i:i + n]], folder / f"sheet-{i // n + 1:02}.jpg")
    print(f"{stopped}. {len(pats)} photographed in {folder}/")
    return stopped


def motion(a, camera=None, confirm=input, port=6454):
    """Test movement channels one at a time: a few positions, then both ends of each moving range."""
    show = json.loads(Path(a.show).read_text())
    fx, p = find_laser(show.get("show", show), a.fixture)
    channels = {c["key"]: c for c in p["channels"]}
    base, asked = Path(a.out or Path("laser-scans") / datetime.now().strftime("motion-%Y-%m-%d-%H%M%S")), []

    def once(text):
        if not asked:
            asked.append(confirm(text))
        return asked[0]

    for key in a.channels.split(","):
        if key not in channels:
            raise SystemExit(f"No channel called {key}. This laser has: {', '.join(channels)}")
        values = set()
        for c in channels[key]["capabilities"]:
            lo, hi = c["min"], c["max"]
            still = "static" in c["tags"] or len(channels[key]["capabilities"]) == 1
            values |= {lo + (hi - lo) * k // 4 for k in range(5)} if still else {lo, hi}
        one = argparse.Namespace(**{**vars(a), "channel": key, "values": ",".join(map(str, sorted(values))), "out": str(base / key), "motion": True})
        if scan(one, camera, once, port) != "Done":
            raise SystemExit("Stopped there, so the channels after it weren't tested.")


def parse_sets(items):
    out = {}
    for item in items or []:
        k, _, v = item.partition("=")
        if not v.isdigit() or int(v) > 255:
            raise SystemExit(f"Write settings as channel=value, not {item}")
        out[k] = int(v)
    return out


def default_camera():
    names = cameras()
    return next((n for n in names if "MacBook" in n or "FaceTime" in n), names[0] if names else sys.exit("No camera found."))


def add_notes(show, results, notes):
    """Add the notes to the show's laser type. What's already catalogued stays as it is."""
    p = next((x for x in show["profiles"] if x["id"] == results["profile"]), None) or sys.exit("That show doesn't have this laser type.")
    key, scanned = results["channel"], {r["value"] for r in results["patterns"]}
    ch = next(c for c in p["channels"] if c["key"] == key)
    head = next((h["name"] for m in p["modes"] for h in m["heads"] if key in h["channels"]), "")
    added = kept = 0
    for n in notes:
        if n["value"] not in scanned:
            raise SystemExit(f"notes.json has value {n['value']}, which wasn't scanned.")
        tags, rating = sorted(set(n.get("tags", []))), int(n.get("rating", 0))
        if results["settings"]:  # only right together with those settings, so it's a look
            values = {**results["settings"], key: n["value"]}
            id_ = "scan-" + "-".join(f"{k}{v}" for k, v in sorted(values.items()))
            if any(l["id"] == id_ or l["values"] == values for l in p["looks"]):
                kept += 1
                continue
            p["looks"].append({"id": id_, "name": n["label"], "head": head, "values": values, "tags": tags, "rating": rating, "sets": [], "builtin": False, "motions": {}})
        elif any(x["value"] == n["value"] for x in ch["values"]):
            kept += 1  # yours
            continue
        else:
            ch["values"].append({"value": n["value"], "label": n["label"], "tags": tags, "rating": rating})
        added += 1
    ch["values"].sort(key=lambda x: x["value"])
    return p, f"{added} added, {kept} you already had left as they are."


def app_open():
    return subprocess.run(["pgrep", "-xi", "lightdeck"], capture_output=True).returncode == 0


def apply(a, data=Path.home() / "Library/Application Support/dev.lightdeck.app"):
    folder, path = Path(a.scan), Path(a.show).resolve()
    results, notes = (json.loads((folder / f).read_text()) for f in ("results.json", "notes.json"))
    if not a.direct:
        doc = json.loads(path.read_text())
        p, said = add_notes(doc.get("show", doc), results, notes)
        out = folder / "laser.lightdeck-fixture"
        out.write_text(json.dumps({"format": "lightdeck-fixture", "profile": p}, indent=2, ensure_ascii=False))
        print(f"{said}\nIn LightDeck: Fixture types > Import LightDeck fixture > {out} > Merge")
        return
    # LightDeck starts from its working copy, which can hold changes not saved to the project
    # yet, so the patterns go in both. While it's open it would write over them.
    if app_open():
        raise SystemExit("LightDeck is open. Quit it first (Cmd+Q).")
    files, prefs = [path], json.loads((data / "prefs.json").read_text())
    if prefs.get("current") and Path(prefs["current"]).resolve() == path:
        files.append(data / "show.json")
    done = []
    for f in files:  # work everything out before writing anything
        doc = json.loads(f.read_text())
        said = add_notes(doc.get("show", doc), results, notes)[1]
        done.append((f, doc, said))
    backup = folder / f"before-{datetime.now():%H%M%S}"
    backup.mkdir()
    for f, doc, said in done:
        shutil.copy2(f, backup / f.name)
        tmp = f.with_name(f.name + ".tmp-write")
        tmp.write_text(json.dumps(doc, indent=2, ensure_ascii=False))
        tmp.replace(f)
        print(f"{f.name}: {said}")
    print(f"The files as they were are in {backup}/")


def aim(a):
    """One photo from the camera, to check where it points. Doesn't touch the laser."""
    cam = Camera(camera_source(a))
    try:
        cam.take(2.0, timeout=30)
        photo = blend(cam.take(0.5))
    except RuntimeError as e:
        raise SystemExit(str(e))
    finally:
        cam.close()
    Path("laser-scans").mkdir(exist_ok=True)
    save(photo, W, H, "laser-scans/aim.jpg")
    print("laser-scans/aim.jpg")


def camera_source(a):
    return ["-f", "avfoundation", "-pixel_format", "nv12", "-framerate", "30", "-video_size", a.size, "-i", f"{a.camera or default_camera()}:none"]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("cameras", help="list the cameras")
    s = sub.add_parser("scan", help="photograph the patterns")
    s.add_argument("show")
    s.add_argument("--fixture", help="the laser's name, if there are several")
    s.add_argument("--channel", default="p1_pattern")
    s.add_argument("--values", default="0-255", help="such as 0-50 or 3,21,48-60")
    m = sub.add_parser("motion", help="photograph how movement channels move a pattern")
    m.add_argument("show")
    m.add_argument("--fixture", help="the laser's name, if there are several")
    m.add_argument("--channels", default="p1_zoom,p1_rotation,p1_position_y,p1_position_x")
    for x, watch in ((s, 1.0), (m, 2.5)):
        x.add_argument("--settle", type=float, default=0.6, help="seconds to wait after each change")
        x.add_argument("--watch", type=float, default=watch, help="seconds to photograph each one")
        x.add_argument("--out", help="folder to save in; give an earlier one to carry on with it")
        x.add_argument("--stay-in", help="an earlier scan's folder: stop if light lands anywhere that scan didn't reach (the camera mustn't have moved)")
        x.add_argument("--equipment-below", type=float, default=1.0, help="with --stay-in: ignore glints beside lit equipment below this height (0 top, 1 bottom), such as 0.85")
        x.add_argument("--on", action="append", help="what turns the laser on (default: mode=50)")
        x.add_argument("--set", action="append", help="other channels to hold, such as p1_gallery=244")
    for x in (s, m, sub.add_parser("aim", help="take one photo, to check where the camera points")):
        x.add_argument("--camera", help="a name from `cameras` (default: the MacBook's)")
        x.add_argument("--size", default="1280x720", help="the camera's picture size")
    g = sub.add_parser("apply", help="turn notes.json into a fixture file, or put it in the show")
    g.add_argument("--direct", action="store_true", help="write the patterns into the show itself (LightDeck must be closed)")
    g.add_argument("scan")
    g.add_argument("show")
    a = ap.parse_args()
    if a.cmd == "cameras":
        print("\n".join(cameras()) or "No camera found.")
    elif a.cmd == "aim":
        aim(a)
    elif a.cmd == "scan":
        a.on = a.on or ["mode=50"]
        scan(a)
    elif a.cmd == "motion":
        a.on, a.set = a.on or ["mode=50"], a.set or ["p1_pattern=75"]  # an arrow shows direction and flips
        motion(a)
    else:
        apply(a)


if __name__ == "__main__":
    main()
