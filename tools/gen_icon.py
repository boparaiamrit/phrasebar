#!/usr/bin/env python3
"""Zero-dependency procedural icon generator for Phrasebar.

Produces:
  - assets/phrasebar.svg  (master vector mark: `;;` trigger + orbital sparkle star)
  - assets/phrasebar.png  (512x512 2x2-supersampled RGBA PNG)
  - assets/phrasebar.ico  (multi-size Windows ICO: 16, 24, 32, 48, 64, 128, 256 px PNG frames)
"""

from __future__ import annotations

import math
import pathlib
import struct
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"


def clamp(v: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return lo if v < lo else (hi if v > hi else v)


def smoothstep(edge0: float, edge1: float, x: float) -> float:
    t = clamp((x - edge0) / (edge1 - edge0))
    return t * t * (3.0 - 2.0 * t)


def sd_rounded_box(px: float, py: float, cx: float, cy: float, hw: float, hh: float, r: float) -> float:
    qx = abs(px - cx) - (hw - r)
    qy = abs(py - cy) - (hh - r)
    return math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - r


def sd_segment(px: float, py: float, ax: float, ay: float, bx: float, by: float) -> float:
    pax, pay = px - ax, py - ay
    bax, bay = bx - ax, by - ay
    denom = bax * bax + bay * bay
    h = clamp((pax * bax + pay * bay) / denom) if denom > 1e-9 else 0.0
    return math.hypot(pax - bax * h, pay - bay * h)


def mix(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def blend(
    dst: tuple[float, float, float, float],
    src_rgb: tuple[float, float, float],
    src_a: float,
) -> tuple[float, float, float, float]:
    if src_a <= 0.0:
        return dst
    dr, dg, db, da = dst
    sr, sg, sb = src_rgb
    out_a = src_a + da * (1.0 - src_a)
    if out_a <= 1e-6:
        return (0.0, 0.0, 0.0, 0.0)
    out_r = (sr * src_a + dr * da * (1.0 - src_a)) / out_a
    out_g = (sg * src_a + dg * da * (1.0 - src_a)) / out_a
    out_b = (sb * src_a + db * da * (1.0 - src_a)) / out_a
    return (out_r, out_g, out_b, out_a)


def sd_four_point_star(px: float, py: float, cx: float, cy: float, radius: float) -> float:
    dx = abs(px - cx) / radius
    dy = abs(py - cy) / radius
    # Smooth concave diamond / 4-point AI sparkle star
    val = (dx ** 0.58 + dy ** 0.58) ** (1.0 / 0.58)
    return (val - 1.0) * radius * 0.62


def sample_semicolon(u: float, v: float, cx: float, cy: float) -> float:
    # Top dot
    d_top = math.hypot(u - cx, v - (cy - 0.088)) - 0.039
    # Bottom comma head + curved tail
    d_bot = math.hypot(u - cx, v - (cy + 0.036)) - 0.040
    d_tail1 = sd_segment(u, v, cx + 0.008, cy + 0.048, cx - 0.012, cy + 0.112) - 0.025
    d_tail2 = sd_segment(u, v, cx - 0.012, cy + 0.112, cx - 0.036, cy + 0.144) - 0.018
    return min(d_top, d_bot, d_tail1, d_tail2)


def sample_icon(u: float, v: float, aa: float) -> tuple[float, float, float, float]:
    d_tile = sd_rounded_box(u, v, 0.5, 0.5, 0.455, 0.455, 0.215)
    tile_a = 1.0 - smoothstep(-aa, aa, d_tile)
    if tile_a <= 0.0:
        return (0.0, 0.0, 0.0, 0.0)

    # Rich obsidian-indigo gradient canvas
    diag = clamp(u * 0.48 + v * 0.62)
    bg_r = mix(14.0, 26.0, diag)
    bg_g = mix(13.0, 20.0, diag)
    bg_b = mix(30.0, 56.0, diag)

    # Dual ambient radial glows: electric violet on left-center, cyan-emerald on right-top
    glow_v = math.exp(-(((u - 0.38) / 0.36) ** 2 + ((v - 0.52) / 0.34) ** 2))
    bg_r = mix(bg_r, 139.0, glow_v * 0.42)
    bg_g = mix(bg_g, 92.0, glow_v * 0.34)
    bg_b = mix(bg_b, 246.0, glow_v * 0.48)

    glow_c = math.exp(-(((u - 0.71) / 0.28) ** 2 + ((v - 0.39) / 0.28) ** 2))
    bg_r = mix(bg_r, 56.0, glow_c * 0.32)
    bg_g = mix(bg_g, 205.0, glow_c * 0.36)
    bg_b = mix(bg_b, 248.0, glow_c * 0.42)

    col: tuple[float, float, float, float] = (bg_r, bg_g, bg_b, tile_a)

    # Subtle inner glass rim
    ring = 1.0 - smoothstep(0.0, aa * 1.8, abs(d_tile + 0.012) - 0.0045)
    col = blend(col, (186.0, 164.0, 255.0), ring * 0.32 * tile_a)

    # Inner dark-glass floating pill silhouette behind the motif
    d_pill = sd_rounded_box(u, v, 0.50, 0.51, 0.355, 0.215, 0.145)
    pill_a = 1.0 - smoothstep(-aa, aa, d_pill)
    if pill_a > 0.0:
        col = blend(col, (17.0, 18.0, 34.0), pill_a * 0.58 * tile_a)
    pill_stroke = 1.0 - smoothstep(-aa, aa, abs(d_pill + 0.004) - 0.004)
    if pill_stroke > 0.0:
        t_x = clamp((u - 0.16) / 0.68)
        sr = mix(167.0, 56.0, t_x)
        sg = mix(139.0, 212.0, t_x)
        sb = mix(250.0, 248.0, t_x)
        col = blend(col, (sr, sg, sb), pill_stroke * 0.52 * tile_a)

    # Crisp double-semicolon `;;` trigger on left half
    d_sc1 = sample_semicolon(u, v, 0.278, 0.505)
    d_sc2 = sample_semicolon(u, v, 0.418, 0.505)
    d_sc = min(d_sc1, d_sc2)

    sc_glow = math.exp(-max(d_sc, 0.0) / 0.032)
    col = blend(col, (167.0, 139.0, 250.0), sc_glow * 0.36 * tile_a)

    sc_a = 1.0 - smoothstep(-aa, aa, d_sc)
    if sc_a > 0.0:
        # Subtle vertical pearl-to-lavender tint on `;;`
        gy = clamp((v - 0.36) / 0.32)
        col = blend(
            col,
            (mix(255.0, 226.0, gy), mix(255.0, 222.0, gy), 255.0),
            sc_a * 0.98 * tile_a,
        )

    # Orbital constellation ring + central 4-point AI rephrase sparkle on right half
    star_cx, star_cy = 0.682, 0.486
    orbit_r = 0.145

    # Soft orbital halo ring
    d_ring = abs(math.hypot(u - star_cx, v - star_cy) - orbit_r) - 0.004
    ring_glow = math.exp(-max(d_ring, 0.0) / 0.018)
    col = blend(col, (99.0, 179.0, 255.0), ring_glow * 0.26 * tile_a)

    # 8 constellation beads around the sparkle star (matching the live floating orb UI!)
    for idx in range(8):
        ang = idx * (2.0 * math.pi / 8.0) - 0.55
        bx = star_cx + orbit_r * math.cos(ang)
        by = star_cy + orbit_r * math.sin(ang)
        rad = 0.011 + 0.008 * ((idx % 4) / 3.0)
        d_b = math.hypot(u - bx, v - by) - rad
        ba = 1.0 - smoothstep(-aa, aa, d_b)
        if ba > 0.0:
            bt = idx / 7.0
            br = mix(196.0, 94.0, bt)
            bgc = mix(181.0, 234.0, bt)
            bb = mix(253.0, 212.0, bt)
            col = blend(col, (br, bgc, bb), ba * 0.92 * tile_a)

    # Main 4-point sparkle star + accent mini-sparkle
    d_star = sd_four_point_star(u, v, star_cx, star_cy, 0.118)
    star_glow = math.exp(-max(d_star, 0.0) / 0.038)
    col = blend(col, (56.0, 189.0, 248.0), star_glow * 0.48 * tile_a)
    star_a = 1.0 - smoothstep(-aa, aa, d_star)
    if star_a > 0.0:
        st = clamp((u - 0.58) / 0.20)
        col = blend(
            col,
            (mix(248.0, 186.0, st), mix(245.0, 252.0, st), 255.0),
            star_a * 0.99 * tile_a,
        )

    d_mini = sd_four_point_star(u, v, 0.778, 0.352, 0.044)
    mini_a = 1.0 - smoothstep(-aa, aa, d_mini)
    if mini_a > 0.0:
        col = blend(col, (110.0, 231.0, 183.0), mini_a * 0.96 * tile_a)

    return col


def render_rgba(size: int) -> bytes:
    buf = bytearray(size * size * 4)
    aa = 0.85 / size
    offsets = (0.25, 0.75)
    idx = 0
    for y in range(size):
        for x in range(size):
            ar = ag = ab = aa_sum = 0.0
            for oy in offsets:
                v = (y + oy) / size
                for ox in offsets:
                    u = (x + ox) / size
                    r, g, b, a = sample_icon(u, v, aa)
                    ar += r * a
                    ag += g * a
                    ab += b * a
                    aa_sum += a
            a_avg = aa_sum * 0.25
            if a_avg > 1e-5:
                buf[idx] = int(clamp(ar / aa_sum, 0.0, 255.0) + 0.5)
                buf[idx + 1] = int(clamp(ag / aa_sum, 0.0, 255.0) + 0.5)
                buf[idx + 2] = int(clamp(ab / aa_sum, 0.0, 255.0) + 0.5)
                buf[idx + 3] = int(clamp(a_avg * 255.0, 0.0, 255.0) + 0.5)
            idx += 4
    return bytes(buf)


def encode_png(width: int, height: int, rgba: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    stride = width * 4
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        raw.extend(rgba[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def encode_ico(sizes: list[int]) -> bytes:
    pngs = [(s, encode_png(s, s, render_rgba(s))) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(pngs))
    offset = 6 + 16 * len(pngs)
    entries = bytearray()
    payload = bytearray()
    for s, data in pngs:
        dim = 0 if s >= 256 else s
        entries.extend(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset))
        payload.extend(data)
        offset += len(data)
    return header + bytes(entries) + bytes(payload)


SVG_SOURCE = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#0e0d1e"/>
      <stop offset="52%" stop-color="#231948"/>
      <stop offset="100%" stop-color="#133d5e"/>
    </linearGradient>
    <linearGradient id="rim" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#a78bfa"/>
      <stop offset="100%" stop-color="#38bdf8"/>
    </linearGradient>
  </defs>
  <rect x="24" y="24" width="464" height="464" rx="110" fill="url(#bg)" stroke="#a78bfa" stroke-opacity="0.32" stroke-width="4"/>
  <rect x="74" y="151" width="364" height="220" rx="74" fill="#111222" fill-opacity="0.62" stroke="url(#rim)" stroke-opacity="0.55" stroke-width="4"/>
  <circle cx="142" cy="214" r="20" fill="#ffffff"/>
  <circle cx="142" cy="277" r="20.5" fill="#f3f0ff"/>
  <path d="M 146 283 Q 138 318 123 333" fill="none" stroke="#e9e4ff" stroke-width="21" stroke-linecap="round"/>
  <circle cx="214" cy="214" r="20" fill="#ffffff"/>
  <circle cx="214" cy="277" r="20.5" fill="#f3f0ff"/>
  <path d="M 218 283 Q 210 318 195 333" fill="none" stroke="#e9e4ff" stroke-width="21" stroke-linecap="round"/>
  <circle cx="349" cy="249" r="74" fill="none" stroke="#63b3ff" stroke-opacity="0.32" stroke-width="3" stroke-dasharray="6 14"/>
  <path d="M 349 188 Q 353 245 410 249 Q 353 253 349 310 Q 345 253 288 249 Q 345 245 349 188 Z" fill="#e6f9ff"/>
  <path d="M 398 158 Q 400 180 422 182 Q 400 184 398 206 Q 396 184 374 182 Q 396 180 398 158 Z" fill="#6ee7b7"/>
</svg>
"""


def main() -> None:
    ASSETS.mkdir(parents=True, exist_ok=True)
    (ASSETS / "phrasebar.svg").write_text(SVG_SOURCE, encoding="utf-8")
    png512 = encode_png(512, 512, render_rgba(512))
    (ASSETS / "phrasebar.png").write_bytes(png512)
    ico = encode_ico([16, 24, 32, 48, 64, 128, 256])
    (ASSETS / "phrasebar.ico").write_bytes(ico)
    print(f"Generated phrasebar.svg, phrasebar.png ({len(png512)} B), phrasebar.ico ({len(ico)} B)")


if __name__ == "__main__":
    main()
