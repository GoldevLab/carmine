"""Rebuild deck.png with Python, Pillow, fontTools, Liberation Serif and librsvg.

The atlas is shipped with the client. No font files or SVG renderer at runtime.
Coordinates are in printer's units on a 240 x 336 poker card, with 8 units
of paper bleed around each cell for mip filtering.
"""
from io import BytesIO
from math import cos, pi, sin
from pathlib import Path
from subprocess import check_output

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.ttLib import TTFont
from PIL import Image


BLACK, RED, PAPER = "#090c14", "#c00620", "#fffefa"
GOLD, BLUE, SKIN = "#f5b92b", "#14488f", "#fff1d4"
SUITS = (
    "M0 -50 C-12 -30 -47 -14 -47 10 C-47 39 -16 42 -4 19 Q-6 40 -24 48 H24 Q6 40 4 19 C16 42 47 39 47 10 C47 -14 12 -30 0 -50Z",
    "M0 48 C-10 27 -49 2 -49 -23 C-49 -52 -15 -58 0 -31 C15 -58 49 -52 49 -23 C49 2 10 27 0 48Z",
    "M0 -52 Q17 -23 41 0 Q17 23 0 52 Q-17 23 -41 0 Q-17 -23 0 -52Z",
    "M-9 -6 C-35 -22 -24 -50 0 -50 C24 -50 35 -22 9 -6 C37 -24 58 1 46 23 C37 40 14 40 4 18 Q6 40 23 48 H-23 Q-6 40 -4 18 C-14 40 -37 40 -46 23 C-58 1 -37 -24 -9 -6Z",
)
RANKS = "2 3 4 5 6 7 8 9 10 J Q K A".split()
FONT = TTFont(check_output(["fc-match", "-f", "%{file}", "Liberation Serif:style=Bold"]).decode())


def lettering(text, x, y, width, height, ink):
    """Fit actual outline bounds, including the Q's tail, into the index box."""
    glyphs = FONT.getGlyphSet()
    names = [FONT.getBestCmap()[ord(ch)] for ch in text]
    outlines, bounds = [], []
    advance = 0
    for name in names:
        pen = SVGPathPen(glyphs)
        glyphs[name].draw(pen)
        glyph = FONT["glyf"][name]
        bounds.append((advance + glyph.xMin, glyph.yMin, advance + glyph.xMax, glyph.yMax))
        outlines.append(f'<path transform="translate({advance} 0)" d="{pen.getCommands()}"/>')
        advance += glyphs[name].width
    left, bottom, right, top = [f(a) for f, a in zip((min, min, max, max), zip(*bounds))]
    return (f'<g fill="{ink}" transform="translate({x} {y}) '
            f'scale({width/(right-left)} {-height/(top-bottom)}) translate({-left} {-top})">'
            + "".join(outlines) + "</g>")


def pip(suit, x, y, size, ink=None):
    ink = ink or (RED if suit in (1, 2) else BLACK)
    return f'<path fill="{ink}" transform="translate({x} {y}) scale({size/100})" d="{SUITS[suit]}"/>'


def double(art):
    return art + f'<g transform="rotate(180 120 168)">{art}</g>'


def spots(n):
    if n <= 3:
        return [(120, y) for y in ([58, 278] if n == 2 else [58, 168, 278])]
    rows = [55, 281] if n <= 5 else [55, 168, 281] if n <= 8 else [55, 130, 206, 281]
    middle = {5: [168], 7: [111], 8: [111, 225], 9: [168], 10: [93, 243]}
    points = [(x, y) for x in (80, 160) for y in rows] + [(120, y) for y in middle.get(n, [])]
    assert len(points) == n
    return points


def rosette(x, y, radius, count, ink):
    petals = "".join(f'<ellipse transform="rotate({i*180/count})" rx="{radius*.22}" ry="{radius}"/>'
                     for i in range(count))
    return f'<g transform="translate({x} {y})" fill="none" stroke="{ink}" stroke-width="1.2">{petals}</g>'


def ace(suit):
    if suit:
        return pip(suit, 120, 168, 127)
    return (lettering("CARMINE", 68, 71, 104, 17, BLACK)
            + pip(0, 120, 168, 146) + pip(0, 120, 167, 128, PAPER)
            + pip(0, 120, 166, 118) + rosette(120, 167, 28, 12, PAPER)
            + pip(0, 120, 167, 26, PAPER)
            + '<path d="M77 254H108L120 248L132 254H163L132 256L120 262L108 256Z"/>')


def court(rank, suit):
    """One engraved half, then the same print turned end for end."""
    king, queen = rank == "K", rank == "Q"
    coat, sash = (RED, BLUE) if suit in (0, 2) else (BLUE, RED)
    hair = (BLACK, GOLD, "#bd5025", BLACK)[suit]
    strand = GOLD if hair == BLACK else BLACK
    face_left = (suit in (0, 3)) != queen
    mirror = "" if face_left else "translate(140 0) scale(-1 1)"
    art = [f'<g transform="translate(50 32)"><g transform="{mirror}" stroke="{BLACK}" '
           'stroke-width="2.2" stroke-linejoin="round" stroke-linecap="round">']

    def path(d, fill="none", stroke=BLACK, w=2):
        art.append(f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{w}"/>')

    def dot(x, y, r, fill, stroke=BLACK):
        art.append(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}" stroke="{stroke}" stroke-width="1.5"/>')

    # Brocade, slashed sleeves and the diagonal collar.
    path("M1 136V93L53 76H94L139 97V136Z", coat)
    path("M1 98L28 88L52 136H1Z M111 85L139 97V136H93Z", sash)
    for x in (9, 21, 119, 131):
        path(f"M{x} 104l5 10 -5 10 -5 -10Z", GOLD, BLACK, 1.3)
        dot(x, 130, 3, PAPER)
    path("M28 85L54 76L107 136H78Z M94 80L110 89L82 115L72 104Z", GOLD)
    path("M36 86L82 133 M47 83L93 133 M100 87L79 108", "none", BLACK, 1.4)
    for i in range(4):
        dot(45 + 11*i, 89 + 12*i, 3, sash)
    path("M52 70L84 65L90 88L69 101L51 87Z", SKIN)
    path("M44 81Q67 104 94 80L91 91L68 105L46 92Z", PAPER)
    if queen:
        for i in range(9):
            dot(47 + 5*i, 94 + 13*sin(pi*i/8), 3, PAPER)
        path("M67 110l7 9 -7 10 -7 -10Z", RED)
    else:
        dot(74, 109, 9, GOLD)
        dot(74, 109, 5, RED)

    # Profile, curls, cheek, engraved eyes and lips.
    path("M49 30Q83 6 102 36L111 75L122 90Q111 99 93 88L77 72L51 60Z", hair)
    for i in range(5):
        x = 79 + i*5
        path(f"M{x} 34q7 9 5 26t13 24q9 4 8 -3", "none", strand, 1.5)
    path("M49 30L87 32L81 57Q89 46 90 56Q90 66 80 65L73 75L56 79Q47 79 47 71L48 63L40 60L48 48Z", SKIN)
    path("M48 44Q56 39 66 46 M49 49Q56 45 63 50Q56 54 49 49 M48 62L53 61", "none", BLACK, 1.6)
    dot(54, 49, 1.9, BLACK)
    path("M47 67L53 65L59 67L51 70Z", RED, RED, 1)
    path("M72 33Q71 49 82 55L85 34Z", hair)
    if king:
        path("M46 71Q63 80 75 57L82 62Q84 92 50 99Q55 93 48 88Q42 83 46 71Z", hair)
        path("M51 77Q63 86 75 68 M51 83Q67 88 76 76 M55 91L68 85", "none", strand, 1.5)
        if suit != 1:
            path("M52 64Q42 58 35 70Q43 67 51 68Q68 76 72 59Q61 67 52 64Z", hair)
    elif queen:
        dot(84, 63, 4, GOLD)
        path("M84 67Q74 81 84 82Q94 81 84 67Z", PAPER)
        path("M66 36Q84 44 81 57Q72 54 66 36Z", GOLD)
    else:
        path("M79 37Q70 58 81 72Q95 86 89 93Q107 86 93 70Q82 60 90 37Z", hair)
        path("M84 42Q76 58 93 77L94 85", "none", strand, 1.6)

    if rank == "J":
        path("M42 27Q34 8 62 8L97 14Q116 20 97 38Z", sash)
        path("M70 21Q87 -2 124 6Q112 25 83 23Z", GOLD)
        path("M76 22L113 10M91 17L98 9M98 15L108 18")
        path("M39 22L100 31L96 41L38 32Z", coat)
        for i in range(5):
            dot(46 + 11*i, 28 + 1.6*i, 2.5, GOLD)
    else:
        path("M45 32L37 5L53 18L57 4L70 18L80 3L87 19L105 7L96 37Z", GOLD)
        path("M42 22L99 26L96 38L44 33Z", sash)
        for i in range(5):
            dot(49 + i*10.5, 28 + i*.9, 3, PAPER if i % 2 else GOLD)
        if queen:
            for x, y in [(37, 5), (57, 4), (80, 3), (105, 7)]:
                dot(x, y, 2.5, RED)
    # Each suit has its own insignia and ornament.
    path("M26 132L17 64", "none", BLACK, 6)
    path("M26 132L17 64", "none", GOLD, 2.5)
    if queen:
        path("M20 88Q3 88 5 72Q19 73 20 88 M19 80Q21 65 34 66Q32 80 19 80", BLUE)
        for i in range(5 + suit):
            t = 2*pi*i/(5 + suit)
            dot(16 + 8*sin(t), 56 + 8*cos(t), 5, RED if suit % 2 else PAPER)
        dot(16, 56, 5, GOLD)
    elif king:
        dot(17, 57, 12, GOLD)
        dot(17, 57, 8, coat)
        art.append(pip(suit, 17, 57, 12, PAPER))
        path("M8 72L28 70 M16 45V37 M11 41H21", "none", BLACK, 3)
    else:
        path("M17 66Q-6 47 25 37Q38 59 17 66Z", GOLD)
        path("M17 66L23 42M19 55L13 51M19 58L26 52")
    path("M35 121L23 116Q13 115 14 104L14 99Q14 94 26 95L34 100L40 110Z", SKIN)
    path("M15 101L24 102M15 106L24 107M18 111L25 112", "none", BLACK, 1.4)
    path("M29 123L39 106L49 113L39 131Z", GOLD)
    path("M1 135H139", "none", GOLD, 3)
    art.append('</g>' + pip(suit, 18 if face_left else 122, 19, 29) + '</g>')
    return (double("".join(art)) +
            f'<rect x="50" y="32" width="140" height="272" stroke="{BLACK}" stroke-width="2.5" fill="none"/>')


def face(rank, suit):
    ink = RED if suit in (1, 2) else BLACK
    w = 41 if rank == "10" else 31 if rank == "J" else 35
    corner = lettering(rank, 27 - w/2, 12, w, 49, ink) + pip(suit, 27, 84, 35)
    if rank == "A":
        art = ace(suit)
    elif rank in "JQK":
        art = court(rank, suit)
    else:
        size = 65 if int(rank) <= 3 else 44 if int(rank) >= 9 else 48
        art = "".join(pip(suit, x, y, size if y <= 168 else -size) for x, y in spots(int(rank)))
    return double(corner) + art


def back():
    cream, wine = "#fff1cf", "#930820"
    art = f'''<rect x="10" y="10" width="220" height="316" rx="10" fill="{wine}"/>
    <rect x="15" y="15" width="210" height="306" rx="6" fill="none" stroke="{cream}" stroke-width="2"/>
    <rect x="20" y="20" width="200" height="296" fill="url(#weave)" stroke="{cream}"/>'''
    half = rosette(120, 91, 65, 20, cream)
    half += f'<circle cx="120" cy="91" r="39" fill="{wine}" stroke="{cream}" stroke-width="3"/>'
    half += rosette(120, 91, 36, 12, cream) + pip(0, 120, 91, 38, cream)
    for x in (43, 197):
        half += rosette(x, 44, 18, 9, cream)
        half += f'<path d="M{x} 81q-30 40 0 70q30 -30 0 -70Z" fill="{wine}" stroke="{cream}" stroke-width="2"/>'
        half += pip(2, x, 117, 29, cream)
    return art + double(half) + rosette(120, 168, 20, 10, cream)


def render():
    tiles = [face(rank, suit) for suit in range(4) for rank in RANKS] + [back()]
    cells = "".join(f'<g transform="translate({8+i%8*256} {8+i//8*352})">{tile}</g>'
                    for i, tile in enumerate(tiles))
    svg = f'''<svg xmlns="http://www.w3.org/2000/svg" width="2048" height="2464">
    <defs><pattern id="weave" patternUnits="userSpaceOnUse" width="16" height="16">
    <path d="M0 8L8 0L16 8L8 16Z" fill="none" stroke="#ffe6bd" stroke-width="1"/>
    <circle cx="8" cy="8" r="1.6" fill="#ffe6bd"/></pattern></defs>
    <rect width="100%" height="100%" fill="{PAPER}"/>{cells}</svg>'''
    data = check_output(["rsvg-convert", "-z", "2"], input=svg.encode())
    image = Image.open(BytesIO(data)).resize((2048, 2464), Image.Resampling.LANCZOS)
    round_cards(image.convert("RGBA")).save(Path(__file__).with_name("deck.png"), optimize=True)


def round_cards(image):
    """Punch antialiased poker corners. The mesh follows the same radius."""
    radius = 0.032 / 0.28 * 120.0
    feather = 1.6
    pixels = image.load()
    for tile in range(53):
        ox = 8 + (tile % 8) * 256
        oy = 8 + (tile // 8) * 352
        for y in range(336):
            py = y + 0.5 - 168.0
            for x in range(240):
                px = x + 0.5 - 120.0
                qx = abs(px) - 120.0 + radius
                qy = abs(py) - 168.0 + radius
                dist = (max(qx, 0.0) ** 2 + max(qy, 0.0) ** 2) ** 0.5 + min(max(qx, qy), 0.0) - radius
                cover = min(1.0, max(0.0, 0.5 - dist / feather))
                r, g, b, a = pixels[ox + x, oy + y]
                pixels[ox + x, oy + y] = (r, g, b, int(round(a * cover)))
    return image


if __name__ == "__main__":
    render()
