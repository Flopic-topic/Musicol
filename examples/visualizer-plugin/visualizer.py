import json
import sys


def send(payload):
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
    sys.stdout.flush()


for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        request = json.loads(line)
    except ValueError:
        continue
    ident = request.get("id")
    method = request.get("method")
    if method == "hello":
        send({"id": ident, "result": {"capabilities": ["ui"]}})
        continue
    if method == "ui":
        params = request.get("params") or {}
        title = params.get("title") or "Ничего не играет"
        artist = params.get("artist") or ""
        position = float(params.get("position_ms") or 0)
        duration = max(float(params.get("duration_ms") or 1), 1)
        items = [{"type": "text", "x": 20, "y": 16, "text": title, "size": 18, "color": "#F2F5F3"},
                 {"type": "text", "x": 20, "y": 44, "text": artist, "size": 13, "color": "#A9B7B1"}]
        progress = min(max(position / duration, 0.0), 1.0)
        for index in range(24):
            height = 20 + int(60 * abs(((index + 1) * 0.37 + progress * 4) % 2 - 1))
            items.append({"type": "rect", "x": 20 + index * 22, "y": 190 - height,
                          "w": 14, "h": height, "r": 3, "fill": "#24D98A"})
        send({"id": ident, "result": {"items": items}})
        continue
    send({"id": ident, "result": {}})
