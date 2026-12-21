"""Local settings and playback progress. The official Bilibili player handles all media."""
import asyncio
import json
import os
from pathlib import Path
import stat
import tempfile

import decky

MAX_BYTES = 128 * 1024


def _check(data):
    if (not isinstance(data, dict) or data.get("version") != 1
            or not isinstance(data.get("settings"), dict)
            or not isinstance(data.get("positions"), dict)
            or not isinstance(data.get("completed"), list)
            or type(data.get("last")) is not int):
        raise ValueError("Invalid video progress")
    return data


def _load(path):
    try:
        meta = path.lstat()
    except FileNotFoundError:
        return None
    if not stat.S_ISREG(meta.st_mode) or meta.st_size > MAX_BYTES:
        raise ValueError("Invalid video progress file")
    return _check(json.loads(path.read_bytes()))


def _save(path, state):
    raw = json.dumps(_check(state), allow_nan=False, separators=(",", ":")).encode()
    if len(raw) > MAX_BYTES:
        raise ValueError("Video progress too large")
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stream:
        staged = Path(stream.name)
        try:
            stream.write(raw)
            stream.flush()
            os.fsync(stream.fileno())
        except BaseException:
            stream.close()
            staged.unlink(missing_ok=True)
            raise
    try:
        os.replace(staged, path)
    finally:
        staged.unlink(missing_ok=True)


class Plugin:
    async def _main(self):
        self._path = Path(decky.DECKY_PLUGIN_SETTINGS_DIR) / "video-progress.json"
        self._lock = asyncio.Lock()
        self._readable = False

    async def get_video_state(self):
        async with self._lock:
            self._readable = False
            state = await asyncio.to_thread(_load, self._path)
            self._readable = True
            return state

    async def save_video_state(self, state):
        async with self._lock:
            if not self._readable:
                raise ValueError("Read video progress before writing")
            await asyncio.to_thread(_save, self._path, state)

    async def _unload(self):
        async with self._lock:
            self._readable = False
