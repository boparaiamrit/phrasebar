#!/usr/bin/env python3
"""Generate README screenshots and the 2000x1000 cover banner for Phrasebar.

Safety rules:
  - Launches `phrasebar.exe --demo-state` (never installs global keyboard hooks).
  - Navigates exclusively via Phrasebar's local loopback socket (`go <page>`).
  - Captures ONLY Phrasebar's own HWND via `PrintWindow(PW_RENDERFULLCONTENT)`.
"""

from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import pathlib
import socket
import subprocess
import sys
import time

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
DOCS_IMG = ROOT / "docs" / "images"
ASSETS = ROOT / "assets"
EXE = ROOT / "target" / "release" / "phrasebar.exe"
INSTANCE_PORT = 24991

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
user32.GetDC.restype = wt.HDC
user32.GetDC.argtypes = [wt.HWND]
user32.ReleaseDC.argtypes = [wt.HWND, wt.HDC]
user32.PrintWindow.argtypes = [wt.HWND, wt.HDC, wt.UINT]
user32.GetWindowRect.argtypes = [wt.HWND, ctypes.POINTER(wt.RECT)]
user32.IsIconic.argtypes = [wt.HWND]
user32.IsWindowVisible.argtypes = [wt.HWND]
user32.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
user32.GetWindowTextW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
gdi32.CreateCompatibleDC.restype = wt.HDC
gdi32.CreateCompatibleDC.argtypes = [wt.HDC]
gdi32.CreateCompatibleBitmap.restype = wt.HBITMAP
gdi32.CreateCompatibleBitmap.argtypes = [wt.HDC, ctypes.c_int, ctypes.c_int]
gdi32.SelectObject.restype = wt.HGDIOBJ
gdi32.SelectObject.argtypes = [wt.HDC, wt.HGDIOBJ]
gdi32.DeleteObject.argtypes = [wt.HGDIOBJ]
gdi32.DeleteDC.argtypes = [wt.HDC]
gdi32.GetDIBits.argtypes = [
    wt.HDC,
    wt.HBITMAP,
    wt.UINT,
    wt.UINT,
    ctypes.c_void_p,
    ctypes.c_void_p,
    wt.UINT,
]


class BIH(ctypes.Structure):
    _fields_ = [
        ("biSize", wt.DWORD),
        ("biWidth", wt.LONG),
        ("biHeight", wt.LONG),
        ("biPlanes", wt.WORD),
        ("biBitCount", wt.WORD),
        ("biCompression", wt.DWORD),
        ("biSizeImage", wt.DWORD),
        ("biXPelsPerMeter", wt.LONG),
        ("biYPelsPerMeter", wt.LONG),
        ("biClrUsed", wt.DWORD),
        ("biClrImportant", wt.DWORD),
    ]


def find_phrasebar_hwnd(target_pid: int) -> int | None:
    found: list[int] = []
    enum_proc = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)

    def check(hwnd: int, _: int) -> bool:
        pid = wt.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value == target_pid and user32.IsWindowVisible(hwnd) and not user32.IsIconic(hwnd):
            buf = ctypes.create_unicode_buffer(64)
            user32.GetWindowTextW(hwnd, buf, 64)
            if buf.value == "Phrasebar":
                found.append(hwnd)
        return True

    user32.EnumWindows(enum_proc(check), 0)
    return found[0] if found else None


def snap_hwnd(hwnd: int) -> Image.Image:
    r = wt.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    w, h = r.right - r.left, r.bottom - r.top
    wdc = user32.GetDC(hwnd)
    mdc = gdi32.CreateCompatibleDC(wdc)
    bmp = gdi32.CreateCompatibleBitmap(wdc, w, h)
    gdi32.SelectObject(mdc, bmp)
    user32.PrintWindow(hwnd, mdc, 2)
    bih = BIH(ctypes.sizeof(BIH), w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    buf = ctypes.create_string_buffer(w * h * 4)
    gdi32.GetDIBits(mdc, bmp, 0, h, buf, ctypes.byref(bih), 0)
    gdi32.DeleteObject(bmp)
    gdi32.DeleteDC(mdc)
    user32.ReleaseDC(hwnd, wdc)
    return Image.frombuffer("RGBA", (w, h), buf.raw, "raw", "BGRA", 0, 1).convert("RGBA")


def send_go(target: str) -> None:
    with socket.create_connection(("127.0.0.1", INSTANCE_PORT), timeout=1.5) as s:
        s.sendall(f"go {target}".encode("utf-8"))


def load_font(name: str, size: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(ASSETS / "fonts" / name), size)


def build_cover(studio_shot: Image.Image) -> Image.Image:
    W, H = 2000, 1000
    base = Image.new("RGBA", (W, H), (11, 11, 22, 255))

    glow_layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow_layer)
    gd.ellipse((-180, -140, 860, 760), fill=(118, 68, 232, 92))
    gd.ellipse((1040, 100, 2120, 1060), fill=(36, 178, 238, 52))
    glow_layer = glow_layer.filter(ImageFilter.GaussianBlur(135))
    base = Image.alpha_composite(base, glow_layer)

    draw = ImageDraw.Draw(base)
    for y in range(28, H, 36):
        for x in range(28, W, 36):
            draw.ellipse((x, y, x + 2, y + 2), fill=(167, 158, 204, 16))

    left_x = 92
    win_x, win_y = 1046, 138
    max_left_col_right = win_x - 68

    icon = Image.open(ASSETS / "phrasebar.png").convert("RGBA").resize((134, 134), Image.Resampling.LANCZOS)
    base.alpha_composite(icon, (left_x, 182))

    f_brand = load_font("Inter-700.ttf", 110)
    f_h1 = load_font("Inter-600.ttf", 38)
    f_sub = load_font("Inter-400.ttf", 23)
    f_pill = load_font("Inter-600.ttf", 20)

    headline = "Type ;; anywhere to rephrase locally on GPU"
    sub1 = "Highlights your trailing sentence & polishes in-place with open GGUF models."
    sub2 = "Zero keylogging (0-byte buffer) · Animated caret orb · 100% Rust + GPUI."

    draw.text((left_x + 156, 188), "phrasebar", font=f_brand, fill=(248, 250, 252, 255))
    draw.text((left_x + 2, 372), headline, font=f_h1, fill=(248, 250, 252, 255))
    draw.text((left_x + 2, 438), sub1, font=f_sub, fill=(168, 173, 204, 255))
    draw.text((left_x + 2, 476), sub2, font=f_sub, fill=(168, 173, 204, 255))

    for txt, fnt, ox in [
        ("phrasebar", f_brand, left_x + 156),
        (headline, f_h1, left_x + 2),
        (sub1, f_sub, left_x + 2),
        (sub2, f_sub, left_x + 2),
    ]:
        right_edge = ox + draw.textbbox((0, 0), txt, font=fnt)[2]
        assert right_edge <= max_left_col_right, f"Text '{txt}' right={right_edge} > {max_left_col_right}"

    pill_rows = [
        ["Zero-Keylogging ;; Trigger", "Animated Caret Constellation"],
        ["Qwen 3 · Qwen 2.5 · Sarvam 4B", "Built-in llama.cpp Vulkan GPU"],
        ["Trailing Sentence Selection", "Starts at Windows Sign-In"],
    ]
    py = 572
    for row in pill_rows:
        px_x = left_x + 2
        for label in row:
            bbox = draw.textbbox((0, 0), label, font=f_pill)
            tw = bbox[2] - bbox[0]
            pw, ph = tw + 42, 52
            assert px_x + pw <= max_left_col_right, f"Pill '{label}' right={px_x + pw} > {max_left_col_right}"
            draw.rounded_rectangle(
                (px_x, py, px_x + pw, py + ph),
                radius=26,
                fill=(20, 21, 36, 240),
                outline=(167, 139, 250, 58),
                width=1,
            )
            draw.text((px_x + 21, py + 13), label, font=f_pill, fill=(239, 241, 255, 255))
            px_x += pw + 16
        py += 68

    target_w = 1040
    ratio = target_w / studio_shot.width
    target_h = int(studio_shot.height * ratio)
    shot_resized = studio_shot.resize((target_w, target_h), Image.Resampling.LANCZOS)

    mask = Image.new("L", (target_w, target_h), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, target_w - 1, target_h - 1), radius=18, fill=255)

    shadow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle(
        (win_x - 8, win_y + 16, win_x + target_w + 10, win_y + target_h + 24),
        radius=24,
        fill=(0, 0, 0, 185),
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(30))
    base = Image.alpha_composite(base, shadow)

    framed = Image.new("RGBA", (target_w, target_h), (0, 0, 0, 0))
    framed.paste(shot_resized, (0, 0), mask)
    ImageDraw.Draw(framed).rounded_rectangle(
        (0, 0, target_w - 1, target_h - 1),
        radius=18,
        outline=(167, 139, 250, 68),
        width=2,
    )
    base.alpha_composite(framed, (win_x, win_y))
    return base.convert("RGB")


def main() -> None:
    DOCS_IMG.mkdir(parents=True, exist_ok=True)
    if "--cover-only" in sys.argv and (DOCS_IMG / "studio.png").exists():
        studio_img = Image.open(DOCS_IMG / "studio.png").convert("RGBA")
        cover = build_cover(studio_img)
        cover.save(DOCS_IMG / "cover.png", optimize=True)
        print(f"Rebuilt docs/images/cover.png ({cover.width}x{cover.height})")
        return

    proc = subprocess.Popen([str(EXE), "--demo-state", f"--ipc-port={INSTANCE_PORT}"])
    try:
        hwnd = None
        for _ in range(50):
            hwnd = find_phrasebar_hwnd(proc.pid)
            if hwnd:
                break
            time.sleep(0.15)
        if not hwnd:
            raise RuntimeError("Phrasebar demo window did not appear")

        time.sleep(0.55)
        send_go("theme:dark")
        time.sleep(0.35)

        shots: dict[str, Image.Image] = {}
        for page, fname in [
            ("studio", "studio.png"),
            ("models", "models.png"),
            ("privacy", "privacy.png"),
            ("system", "system.png"),
        ]:
            send_go(page)
            time.sleep(0.45)
            img = snap_hwnd(hwnd)
            img.convert("RGB").save(DOCS_IMG / fname, quality=95)
            shots[page] = img
            print(f"Saved docs/images/{fname} ({img.width}x{img.height})")

        cover = build_cover(shots["studio"])
        cover.save(DOCS_IMG / "cover.png", optimize=True)
        print(f"Saved docs/images/cover.png ({cover.width}x{cover.height})")

        try:
            send_go("quit")
        except OSError:
            pass
    finally:
        try:
            proc.wait(timeout=3.0)
        except subprocess.TimeoutExpired:
            proc.terminate()


if __name__ == "__main__":
    main()
