"""Test the packaged Windows 11 player's resume latency. Requires 64-bit Python."""
import ctypes as c
from statistics import mean
from ctypes import wintypes as wt
import subprocess
import sys
import time
from pathlib import Path

user = c.windll.user32
gdi = c.windll.gdi32
kernel = c.windll.kernel32
user.SetProcessDpiAwarenessContext(c.c_void_p(-4))
clock = time.perf_counter


def window(name):
    return user.FindWindowW('TheWallpaperIncident.' + name, None)


def title():
    text = c.create_unicode_buffer(128)
    user.GetWindowTextW(window('Controller'), text, len(text))
    return text.value


def pid(hwnd):
    owner = wt.DWORD()
    user.GetWindowThreadProcessId(hwnd, c.byref(owner))
    return owner.value


def private_ram():
    # PrivateWorkingSetSize in PROCESS_MEMORY_COUNTERS_EX2 on x64 Windows.
    total = 0
    for name in ('Controller', 'Renderer'):
        hwnd = window(name)
        if not hwnd:
            continue
        handle = kernel.OpenProcess(0x410, False, pid(hwnd))
        counters = (c.c_uint64 * 12)()
        try:
            if not handle or not c.windll.psapi.GetProcessMemoryInfo(handle, c.byref(counters), c.sizeof(counters)):
                raise OSError("Cannot measure The Wallpaper Incident's private working set")
            total += counters[10]
        finally:
            kernel.CloseHandle(handle)
    return round(total / 1048576, 2)


def pixels(still=False):
    # Read only the player's own wallpaper layer. No desktop screenshots.
    parent = user.FindWindowW('Progman', None)
    layer = user.FindWindowExW(parent, 0, 'TheWallpaperIncident.Surface', 'Incident still' if still else 'Incident video')
    if not layer or not user.IsWindowVisible(layer) or pid(layer) != pid(window('Controller' if still else 'Renderer')):
        return None
    w, h = user.GetSystemMetrics(0), user.GetSystemMetrics(1)
    ref = user.GetDC(layer)
    dc = gdi.CreateCompatibleDC(ref)
    bitmap = gdi.CreateCompatibleBitmap(ref, w, h)
    old = gdi.SelectObject(dc, bitmap)
    try:
        if not user.PrintWindow(layer, dc, 2):
            return None
        return tuple(gdi.GetPixel(dc, x * w // 12, y * h // 8) for x in range(1, 12) for y in range(1, 8))
    finally:
        gdi.SelectObject(dc, old)
        gdi.DeleteObject(bitmap)
        gdi.DeleteDC(dc)
        user.ReleaseDC(layer, ref)


def wait_for(condition, seconds=15):
    deadline = clock() + seconds
    while clock() < deadline:
        if condition():
            return
        time.sleep(.015)
    raise RuntimeError('Timed out. Last status ' + repr(title()))


def command(number):
    if pid(window('Controller')) != proc.pid:
        raise RuntimeError("The test player is no longer running")
    user.PostMessageW(window('Controller'), 0x111, number, 0)


def measure_motion():
    start = clock()
    command(7)
    wait_for(lambda: title().endswith('Playing'))
    reported = clock()
    first = pixels()
    wait_for(lambda: (sample := pixels()) and len(set(sample)) > 2 and sample != first, 6)
    return round((reported-start)*1000), round((clock()-start)*1000)


if __name__ == '__main__':
    if len(sys.argv) != 3 or c.sizeof(c.c_void_p) != 8:
        raise SystemExit('Usage with 64-bit Python: python tools/measure_resume.py EXE VIDEO')
    if window('Controller'):
        raise SystemExit('Exit The Wallpaper Incident first.')
    binary = Path(sys.argv[1]).resolve()
    clip = Path(sys.argv[2]).resolve()
    print(binary, clip.name, flush=True)
    proc = subprocess.Popen([str(binary), '--keep-playing', str(clip)])
    try:
        wait_for(lambda: title().endswith('Playing'))
        if pid(window('Controller')) != proc.pid:
            raise RuntimeError('Another session is running.')
        ram = []
        for _ in range(10):
            time.sleep(.5)
            ram.append(private_ram())
        print('Mean private working set over 5 s (MiB)', round(mean(ram), 2), flush=True)
        command(6)
        wait_for(lambda: title().endswith('Paused'))
        time.sleep(.35)
        print('Warm resume (status, motion ms)', measure_motion(), flush=True)
        time.sleep(1)
        start = clock()
        command(6)
        wait_for(lambda: title().endswith('Paused'))
        # Let any frame already queued by the decoder reach the surface.
        time.sleep(.8)
        before = pixels()
        wait_for(lambda: title().endswith('Sleeping') and not window('Renderer'))
        print('Sleep after ms', round((clock()-start)*1000), 'private MiB', private_ram(), flush=True)
        snapshot = pixels(still=True)
        print('Held frame', 'distinct colors', len(set(snapshot or [])), 'same as pause', snapshot == before, flush=True)
        print('Cold resume (status, motion ms)', measure_motion(), flush=True)
        time.sleep(2)
        print('After resume private MiB', private_ram(), flush=True)
        if not before or snapshot != before:
            raise RuntimeError('The paused video frame was lost.')
    finally:
        if pid(window('Controller')) == proc.pid:
            command(5)
        proc.wait(timeout=6)
        assert proc.returncode == 0
