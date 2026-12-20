"""Плагин загрузок для Musicol: протокол по stdin/stdout, работа через yt-dlp.

Пример и одновременно рабочий загрузчик. Ядро Musicol ничего не знает про площадки:
оно присылает запрос и забирает путь к готовому файлу.
"""

import json
import os
import shutil
import subprocess
import sys

sys.stdout.reconfigure(encoding="utf-8")
sys.stdin.reconfigure(encoding="utf-8")


def send(payload):
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def find_tool(name):
    here = os.path.dirname(os.path.abspath(__file__))
    for candidate in (os.path.join(here, name), name):
        if candidate == name or os.path.isfile(candidate):
            found = shutil.which(candidate)
            if found:
                return found
    return None


def search(query, limit):
    ytdlp = find_tool("yt-dlp") or find_tool("yt-dlp.exe")
    if not ytdlp:
        raise RuntimeError("не найден yt-dlp.exe рядом с плагином или в PATH")
    output = subprocess.run(
        [ytdlp, f"ytsearch{limit}:{query}", "--dump-single-json", "--no-playlist", "--no-warnings"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=60,
    )
    if output.returncode != 0:
        raise RuntimeError("yt-dlp не нашёл ничего")
    data = json.loads(output.stdout)
    entries = data.get("entries") or []
    return [
        {
            "hit": item.get("webpage_url") or item.get("url"),
            "title": item.get("title") or "",
            "author": item.get("uploader") or item.get("channel") or "",
            "duration_s": float(item.get("duration") or 0),
        }
        for item in entries
        if item.get("webpage_url") or item.get("url")
    ]


def download(target, out_dir, ident):
    ytdlp = find_tool("yt-dlp") or find_tool("yt-dlp.exe")
    if not ytdlp:
        raise RuntimeError("не найден yt-dlp.exe рядом с плагином или в PATH")
    os.makedirs(out_dir, exist_ok=True)
    before = set(os.listdir(out_dir))
    process = subprocess.Popen(
        [
            ytdlp,
            target,
            "--extract-audio",
            "--audio-format",
            "mp3",
            "--audio-quality",
            "0",
            "--no-playlist",
            "--newline",
            "-o",
            os.path.join(out_dir, "%(uploader)s - %(title)s.%(ext)s"),
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    for line in process.stdout:
        marker = "%"
        if marker in line:
            head = line.split(marker)[0].strip().split()
            if head:
                try:
                    percent = float(head[-1])
                except ValueError:
                    continue
                send({"event": "progress", "target": target, "percent": percent})
    process.wait()
    if process.returncode != 0:
        raise RuntimeError("yt-dlp не смог скачать")
    fresh = [name for name in os.listdir(out_dir) if name not in before]
    if not fresh:
        raise RuntimeError("файл не появился в папке")
    newest = max(fresh, key=lambda name: os.path.getmtime(os.path.join(out_dir, name)))
    send({"id": ident, "result": {"path": os.path.join(out_dir, newest)}})


def handle(message):
    method = message.get("method")
    params = message.get("params") or {}
    ident = message.get("id")
    if method == "hello":
        send({"id": ident, "result": {"capabilities": ["search", "download"]}})
    elif method == "search":
        query = (params.get("query") or "").strip()
        limit = int(params.get("limit") or 10)
        send({"id": ident, "result": search(query, limit)})
    elif method == "download":
        target = (params.get("target") or "").strip()
        out_dir = params.get("out") or "."
        download(target, out_dir, ident)
    else:
        send({"id": ident, "error": f"неизвестный метод: {method}"})


def main():
    while True:
        line = sys.stdin.readline()
        if not line:
            break
        line = line.strip()
        if not line:
            continue
        try:
            handle(json.loads(line))
        except Exception as error:  # ошибку показываем ядру, процесс не падает
            ident = None
            try:
                ident = json.loads(line).get("id")
            except Exception:
                pass
            send({"id": ident, "error": str(error)})


if __name__ == "__main__":
    main()
