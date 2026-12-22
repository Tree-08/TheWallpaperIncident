"""Generate the optional, seamless Tides sample. Development only: pip install numpy av."""
from pathlib import Path
import av
import numpy as np

WIDTH, HEIGHT, FPS, SECONDS = 1280, 720, 24, 8
x = np.linspace(0, 1, WIDTH, dtype=np.float32)[None, :]
y = np.linspace(0, 1, HEIGHT, dtype=np.float32)[:, None]
tau = np.float32(2 * np.pi)
blue = np.array([34, 83, 174], np.float32)
mint = np.array([74, 239, 218], np.float32)
purple = np.array([164, 96, 245], np.float32)


def frame(t):
    # A moving backlight shines between five translucent folded waves.
    focus = (x - .74 - .09 * np.cos(t)) ** 2 + (y - .38 - .06 * np.sin(t)) ** 2
    rgb = np.array([4, 9, 24], np.float32) + np.exp(-5 * focus)[..., None] * blue * .56
    for i in range(5):
        phase = t + i * .74
        curve = (.42 + i * .113 + .136 * np.sin(5.3 * x + i * .89 + .52 * np.sin(phase))
                 + .12 * np.cos(3.4 * x + i * .43 + .41 * np.cos(phase))
                 + .076 * np.sin(8 * x + phase) - .15 * x)
        d = y - curve
        light = .5 + .5 * np.cos(6.1 * x + phase)
        hue = (light[..., None] * mint + (1 - light[..., None]) * purple)
        body = np.exp(-np.abs(d) * (7 + 14 * light))
        rim = np.exp(-np.abs(d) * 350)
        sheen = body * (.35 + .48 * light) + .32 * rim
        surface = np.array([3, 9, 24], np.float32) + sheen[..., None] * hue
        alpha = np.clip(d * HEIGHT + .5, 0, 1)[..., None]
        rgb += (surface - rgb) * alpha * .91
    rgb *= (.34 + .66 * np.sin(x * 2.1))[..., None]
    return np.clip(rgb, 0, 255).astype(np.uint8)


if __name__ == "__main__":
    path = Path(__file__).resolve().parents[1] / "portable" / "Tides.mp4"
    path.parent.mkdir(exist_ok=True)
    with av.open(str(path), "w", options={"movflags": "+faststart"}) as out:
        stream = out.add_stream("libx264", rate=FPS)
        stream.width, stream.height, stream.pix_fmt = WIDTH, HEIGHT, "yuv420p"
        stream.options = {"crf": "21", "preset": "medium", "g": str(FPS * 2)}
        for n in range(FPS * SECONDS):
            pixels = frame(tau * n / (FPS * SECONDS))
            out.mux(stream.encode(av.VideoFrame.from_ndarray(pixels, format="rgb24")))
        out.mux(stream.encode())
    print(f"{path.name}  {path.stat().st_size:,} bytes")
