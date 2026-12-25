#!/usr/bin/env python3
"""Draw the icons of the interface: one row of white 64 px squares.

    icons.py            write crates/kepler-view/assets/ui/icons.png (needs rsvg-convert)
    icons.py --names    list them in order, as `Icon` in ui/look.rs has them

Made for KEPLER, CC0. Lines on a 24 x 24 grid, 1.6 wide, round ends."""
import pathlib
import subprocess
import sys

OUT = pathlib.Path(__file__).resolve().parent.parent / "crates/kepler-view/assets/ui/icons.png"


def p(d, fill=False):
    return f'<path d="{d}" ' + ('fill="#fff" stroke="none"/>' if fill else "/>")


def c(x, y, r, fill=False):
    return f'<circle cx="{x}" cy="{y}" r="{r}" ' + ('fill="#fff" stroke="none"/>' if fill else "/>")


CLOUD = "M7 {b}h9.5a3.5 3.5 0 0 0 .6-6.95A5.2 5.2 0 0 0 7.1 {a}A3.5 3.5 0 0 0 7 {b}z"
FLAKE = "".join(p(f"M12 12L{x} {y}") for x, y in
                [(12, 3.5), (12, 20.5), (4.64, 7.75), (19.36, 16.25), (4.64, 16.25), (19.36, 7.75)])
FLAKE += p("M9.8 4.9L12 7l2.2-2.1M9.8 19.1L12 17l2.2 2.1M4.8 10.6l2.9-.9-.7-2.9M19.2 13.4l-2.9.9.7 2.9"
           "M7 17.2l.7-2.9-2.9-.9M17 6.8l-.7 2.9 2.9.9")
RAYS = p("M12 2.8v2.4M12 18.8v2.4M2.8 12h2.4M18.8 12h2.4M5.5 5.5l1.7 1.7M16.8 16.8l1.7 1.7M5.5 18.5l1.7-1.7M16.8 7.2l1.7-1.7")


def chevrons(n):
    wide, start = 4.6, 12 - (n - 1) * 2.3 - 2.2
    return "".join(p(f"M{start + i * wide:.2f} 7l4.6 5-4.6 5") for i in range(n))


ICONS = {
    "people": c(9, 8, 3.1) + p("M3.2 19.2c.3-3.7 2.6-5.7 5.8-5.7s5.5 2 5.8 5.7M15.4 5.3a3 3 0 0 1 0 5.5M17.2 13.9c2.2.7 3.4 2.5 3.6 5.3"),
    "grain": p("M12 21V9.5M12 9.5c-1.7-1.5-1.7-4.4 0-6.3 1.7 1.9 1.7 4.8 0 6.3zM12 14.2c-2.6.2-4.6-1.4-4.9-4 2.6-.2 4.6 1.4 4.9 4zM12 14.2c2.6.2 4.6-1.4 4.9-4-2.6-.2-4.6 1.4-4.9 4zM12 18.8c-2.6.2-4.6-1.4-4.9-4 2.6-.2 4.6 1.4 4.9 4zM12 18.8c2.6.2 4.6-1.4 4.9-4-2.6-.2-4.6 1.4-4.9 4z"),
    "coin": c(12, 12, 8.4) + c(12, 12, 5.2) + p("M12 9.6v4.8"),
    "bowl": p("M3.5 11.5h17c0 4.6-3.3 7.6-8.5 7.6s-8.5-3-8.5-7.6zM9 8.2c-1-1.2 1-2.2 0-3.6M13.2 8.2c-1-1.2 1-2.2 0-3.6"),
    "sun": c(12, 12, 4.1) + RAYS,
    "moon": p("M19.6 14.6A8.2 8.2 0 0 1 9.4 4.4a8.2 8.2 0 1 0 10.2 10.2z"),
    "cloud": p(CLOUD.format(a="9.6", b="18")),
    "rain": p(CLOUD.format(a="6.1", b="14.5")) + p("M8.6 17.6l-1 2.7M12.6 17.6l-1 2.7M16.6 17.6l-1 2.7"),
    "snow": FLAKE,
    "drought": c(12, 7.6, 3.2) + p("M12 1.9v.9M5.9 7.6h.9M17.2 7.6h.9M7.7 3.3l.6.6M16.3 3.3l-.6.6M3 15.4h18M8 15.4l1.7 2.6-1.4 3M14.6 15.4l-1 2.4 2.6 1.4.2 1.8"),
    "pause": p("M8.7 6.5v11M15.3 6.5v11"),
    "speed1": chevrons(1), "speed2": chevrons(2), "speed3": chevrons(3), "speed4": chevrons(4),
    "skip": p("M6.5 6.5l7.5 5.5-7.5 5.5zM17.5 6.5v11"),
    "map": p("M3.5 6.6l5.6-2.3 5.8 2.3 5.6-2.3v13.1l-5.6 2.3-5.8-2.3-5.6 2.3zM9.1 4.3v13.1M14.9 6.6v13.1"),
    "book": p("M12 6.6C10 5 7 4.5 3.6 4.7v13.2c3.4-.2 6.4.3 8.4 1.9 2-1.6 5-2.1 8.4-1.9V4.7C17 4.5 14 5 12 6.6zM12 6.6v13.2"),
    "menu": p("M4.5 7.2h15M4.5 12h15M4.5 16.8h15"),
    "powers": p("M12 2.9c.9 5.4 3.7 8.2 9.1 9.1-5.4.9-8.2 3.7-9.1 9.1-.9-5.4-3.7-8.2-9.1-9.1 5.4-.9 8.2-3.7 9.1-9.1z"),
    "close": p("M6.5 6.5l11 11M17.5 6.5l-11 11"),
    "stores": p("M3.8 10.4L12 4.2l8.2 6.2M5.6 9.4v10.4h12.8V9.4M9.2 19.8v-6.4h5.6v6.4"),
    "settlers": c(8.2, 7.6, 2.8) + p("M3 18.8c.2-3.4 2.2-5.3 5.2-5.3 1.4 0 2.6.4 3.5 1.2M13.4 17.4h7.2M17.6 14.2l3.2 3.2-3.2 3.2"),
    "fever": p("M9.7 13.9V5.4a2.3 2.3 0 0 1 4.6 0v8.5a4.3 4.3 0 1 1-4.6 0zM12 9v7") + c(12, 17.4, 1.5, True),
    "back": p("M14.8 6l-6 6 6 6"),
    "list": p("M9 7h11M9 12h11M9 17h11") + c(4.8, 7, 1.1, True) + c(4.8, 12, 1.1, True) + c(4.8, 17, 1.1, True),
    "strike": p("M13.6 2.8L6 13.4h5l-1.2 7.8 8-11.2h-5.2z"),
    "heal": p("M12 20.2C6.2 16.4 3.3 13 3.3 9.4a4.4 4.4 0 0 1 8.7-1.3 4.4 4.4 0 0 1 8.7 1.3c0 3.6-2.9 7-8.7 10.8zM12 9.6v5.2M9.4 12.2h5.2"),
    "idea": p("M9.4 17.2c0-2.6-3.2-3.6-3.2-7.6a5.8 5.8 0 0 1 11.6 0c0 4-3.2 5-3.2 7.6zM9.6 19.4h4.8M10.6 21.5h2.8"),
}


def main():
    if sys.argv[1:] == ["--names"]:
        print("\n".join(ICONS))
        return
    cells = "".join(f'<g transform="translate({i * 24} 0)">{shape}</g>' for i, shape in enumerate(ICONS.values()))
    wide = 24 * len(ICONS)
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {wide} 24" width="{wide}" height="24">'
           f'<g fill="none" stroke="#fff" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{cells}</g></svg>')
    OUT.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["rsvg-convert", "-w", str(64 * len(ICONS)), "-h", "64", "-o", OUT], input=svg.encode(), check=True)


if __name__ == "__main__":
    main()
