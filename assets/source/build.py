# /// script
# requires-python = ">=3.14"
# dependencies = [
#     "fonttools>=4.69",
#     "numpy>=2.6",
#     "shapely>=2.2",
# ]
# ///
"""Draw the qqef icon, banner and logos as SVG files in the assets folder.

Run with `uv run assets/source/build.py`.
"""

import math
from dataclasses import dataclass
from itertools import pairwise, starmap
from pathlib import Path
from typing import TYPE_CHECKING

import numpy as np
import numpy.typing as npt
from fontTools.pens.basePen import decomposeQuadraticSegment
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from shapely import affinity
from shapely.geometry import (
    LinearRing,
    LineString,
    MultiPolygon,
    Point,
    Polygon,
    box,
)
from shapely.ops import unary_union

if TYPE_CHECKING:
    from collections.abc import Callable, Iterable, Sequence

    from shapely.geometry.base import BaseGeometry

type Coord = tuple[float, float]
type Floats = npt.NDArray[np.float64]

SOURCE_DIR = Path(__file__).resolve().parent
FONT_PATH = SOURCE_DIR / 'Fredoka.ttf'
UNITS_PER_EM = 1000  # Fredoka's grid size
OUTPUT_DIR = SOURCE_DIR.parent

TITLE = 'qqef, the (Q)Cute QML Exceptional Formatter'
TAGLINE = '(Q)Cute QML Exceptional Formatter'

INK = '#3d1c47'
CREAM = '#fff3dc'
EYE_GLOW = '#ff86bb'
WHITE = '#fff'
PINK_FILL = 'url(#pink)'
CREAM_FILL = 'url(#cream)'

# Shapes are drawn around the centre of a cat's head, then scaled into place
HEAD_WIDTH = 180  # Half the width
HEAD_HEIGHT = 146  # Half the height, which is also the baseline of the letters
OUTLINE = 14
HALO = 12  # White sticker border outside the outline
BORDER = OUTLINE + HALO
MIN_LETTER_GAP = 2 * BORDER + 18  # Keeps the white borders apart

ICON_SIZE = 512
ICON_CONTENT = 504

BANNER_WIDTH = 1280
BANNER_HEIGHT = 480
WORD_HEIGHT = 344
TAGLINE_SIZE = 38
TAGLINE_EDGE = 5  # White edge that keeps the tagline readable on dark pages
LOGO_PADDING = 8

# x, y, radius
BUBBLES = (
    (52, 110, 74),
    (150, 452, 66),
    (1236, 330, 88),
    (1148, 12, 36),
    (1050, 478, 46),
    (300, 14, 24),
    (36, 300, 17),
    (1190, 196, 13),
    (186, 30, 12),
)
# x, y, angle, scale
PAWS = (
    (118, 226, -18, 0.95),
    (50, 392, 14, 0.9),
    (1196, 92, 16, 1),
    (1140, 428, -14, 0.85),
    (256, 412, 20, 0.7),
    (770, 40, 14, 0.62),
)
# x, y, scale
SPARKLES = (
    (152, 68, 0.62),
    (98, 322, 0.75),
    (218, 352, 0.45),
    (1128, 150, 0.7),
    (1250, 190, 0.5),
    (1040, 388, 0.55),
    (664, 28, 0.42),
    (420, 30, 0.4),
)

PAW_SHAPE = (
    '<path d="M0 -4C16 -4 28 14 24 26C20 36 8 30 0 30C-8 30 -20 36 -24 26'
    'C-28 14 -16 -4 0 -4Z"/>'
    '<ellipse cx="-27" cy="-4" rx="8" ry="11" transform="rotate(-25 -27 -4)"/>'
    '<ellipse cx="-10" cy="-20" rx="8.5" ry="12"/>'
    '<ellipse cx="10" cy="-20" rx="8.5" ry="12"/>'
    '<ellipse cx="27" cy="-4" rx="8" ry="11" transform="rotate(25 27 -4)"/>'
)
SPARKLE_SHAPE = 'M0 -20C3 -6 6 -3 20 0C6 3 3 6 0 20C-3 6 -6 3 -20 0C-6 -3 -3 -6 0 -20Z'


# Geometry


def grow(shape: BaseGeometry, distance: float) -> BaseGeometry:
    """Offset a shape outwards, or inwards when `distance` is negative."""
    return shape.buffer(distance, quad_segs=64)


def oval(x: float, y: float, radius_x: float, radius_y: float) -> BaseGeometry:
    circle = grow(Point(0, 0), 1)
    return affinity.translate(affinity.scale(circle, radius_x, radius_y), x, y)


def stroke(points: Sequence[Coord], width: float) -> BaseGeometry:
    return grow(LineString(points), width / 2)


def close_gaps(shape: BaseGeometry, radius: float) -> BaseGeometry:
    """Round concave corners and fill gaps narrower than twice `radius`."""
    return grow(grow(shape, radius), -radius)


def round_corners(
    shape: BaseGeometry, *, concave: float, convex: float
) -> BaseGeometry:
    return grow(grow(close_gaps(shape, concave), -convex), convex)


def polygons(shape: BaseGeometry) -> list[Polygon]:
    if isinstance(shape, Polygon):
        return [shape]
    if isinstance(shape, MultiPolygon):
        return list(shape.geoms)
    msg = f'Expected polygons, got {shape.geom_type}'
    raise TypeError(msg)


def polar(radius: float, degrees: float) -> Coord:
    angle = math.radians(degrees)
    return radius * math.cos(angle), radius * math.sin(angle)


def arc(
    center: Coord, radius: float, start: float, end: float, steps: int = 160
) -> list[Coord]:
    """Sample an arc between two angles in degrees, clockwise from the right."""
    return [
        (center[0] + x, center[1] + y)
        for x, y in (
            polar(radius, float(angle)) for angle in np.linspace(start, end, steps)
        )
    ]


# Curve fitting


def fit_curves(
    points: Floats, start_tangent: Floats, end_tangent: Floats, tolerance: float
) -> list[Floats]:
    """Fit cubic Bézier curves to points with Schneider's algorithm."""
    first, last = points[0], points[-1]
    steps = np.diff(points, axis=0)
    distances = np.r_[0, np.cumsum(np.hypot(steps[:, 0], steps[:, 1]))]
    length = distances[-1]
    t = distances / length
    curve = errors = np.empty(0)

    # Fit a curve, then move each t to the spot on it nearest to its point
    for _ in range(6):
        weights = np.array(
            [
                (1 - t) ** 3,
                3 * t * (1 - t) ** 2,
                3 * t * t * (1 - t),
                t**3,
            ]
        )
        start_pull = weights[1][:, None] * start_tangent
        end_pull = weights[2][:, None] * end_tangent
        rest = (
            points
            - (weights[0] + weights[1])[:, None] * first
            - (weights[2] + weights[3])[:, None] * last
        )
        cross = np.sum(start_pull * end_pull)
        matrix = [[np.sum(start_pull**2), cross], [cross, np.sum(end_pull**2)]]
        target = [np.sum(start_pull * rest), np.sum(end_pull * rest)]
        try:
            handles = np.linalg.solve(matrix, target)
        except np.linalg.LinAlgError:
            handles = np.zeros(2)
        if handles.min() < length * 0.02:
            handles = np.full(2, length / 3)

        curve = np.array(
            [
                first,
                first + start_tangent * handles[0],
                last + end_tangent * handles[1],
                last,
            ]
        )
        offsets = weights.T @ curve - points
        errors = np.hypot(offsets[:, 0], offsets[:, 1])
        slope = (
            3 * ((1 - t) ** 2)[:, None] * (curve[1] - curve[0])
            + 6 * (t * (1 - t))[:, None] * (curve[2] - curve[1])
            + 3 * (t * t)[:, None] * (curve[3] - curve[2])
        )
        slope_size = np.maximum(np.sum(slope**2, axis=1), 1e-9)
        # Assigning to t itself sends Pyright into an endless loop
        t[:] = np.clip(t - np.sum(offsets * slope, axis=1) / slope_size, 0, 1)

    if errors.max() < tolerance or len(points) < 6:
        return [curve]

    split = min(max(int(errors.argmax()), 2), len(points) - 3)
    tangent = points[split + 1] - points[split - 1]
    tangent /= np.hypot(*tangent)
    return [
        *fit_curves(points[: split + 1], start_tangent, -tangent, tolerance),
        *fit_curves(points[split:], tangent, end_tangent, tolerance),
    ]


def ring_path(ring: LinearRing) -> str:
    """Turn a closed ring of many points into a few smooth curves."""
    line = LineString(ring.coords)
    count = max(int(line.length / 1.2), 24)
    points = np.array(
        [
            line.interpolate(index / count, normalized=True).coords[0]
            for index in range(count)
        ]
    )

    def tangent(index: int) -> Floats:
        step = points[(index + 1) % count] - points[(index - 1) % count]
        return step / np.hypot(*step)

    quarters = [*(count * quarter // 4 for quarter in range(4)), count]
    curves = [
        curve
        for start, end in pairwise(quarters)
        for curve in fit_curves(
            points[np.arange(start, end + 1) % count],
            tangent(start),
            -tangent(end),
            0.06,
        )
    ]

    def pair(point: Floats) -> str:
        return f'{point[0]:.2f} {point[1]:.2f}'

    segments = ''.join('C' + ' '.join(map(pair, curve[1:])) for curve in curves)
    return f'M{pair(curves[0][0])}{segments}Z'


# SVG


def path(shape: BaseGeometry, fill: str, extra: str = '') -> str:
    data = ''.join(
        ring_path(ring)
        for polygon in polygons(shape)
        for ring in (polygon.exterior, *polygon.interiors)
    )
    return f'<path fill="{fill}" fill-rule="evenodd" {extra} d="{data}"/>'


def line(data: str, width: float, color: str, opacity: float = 1) -> str:
    return (
        f'<path fill="none" stroke="{color}" stroke-width="{width}"'
        ' stroke-linecap="round" stroke-linejoin="round"'
        f' opacity="{opacity}" d="{data}"/>'
    )


def ellipse(x: float, y: float, radius_x: float, radius_y: float) -> str:
    return f'<ellipse cx="{x}" cy="{y}" rx="{radius_x}" ry="{radius_y}"/>'


def outlined(shape: BaseGeometry, fill: str) -> str:
    # The extra offset rounds the outline's inner corners
    outline = grow(grow(shape, OUTLINE + 4), -4)
    return path(outline, INK) + path(shape, fill)


def sticker(shape: BaseGeometry) -> str:
    return path(close_gaps(grow(shape, BORDER), 22), WHITE)


def place(content: str, x: float, y: float, scale: float) -> str:
    transform = f'translate({x:.2f} {y:.2f}) scale({scale:.4f})'
    return f'<g transform="{transform}">{content}</g>'


def stops(start: str, end: str) -> str:
    return (
        f'<stop offset="0" stop-color="{start}"/><stop offset="1" stop-color="{end}"/>'
    )


def vertical_gradient(name: str, top: int, bottom: int, start: str, end: str) -> str:
    return (
        f'<linearGradient id="{name}" gradientUnits="userSpaceOnUse"'
        f' x1="0" y1="{top}" x2="0" y2="{bottom}">'
        f'{stops(start, end)}</linearGradient>'
    )


FILLS = vertical_gradient('cream', -190, 146, '#fffdf4', '#ffeec6') + vertical_gradient(
    'pink', -200, 170, '#ffb5d8', '#ff74b2'
)


def write_svg(
    name: str,
    size: tuple[int, int],
    body: str,
    *,
    defs: str = FILLS,
    title: str = TITLE,
) -> None:
    width, height = size
    (OUTPUT_DIR / f'{name}.svg').write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}"'
        f' role="img" aria-label="{title}">\n'
        f'<title>{title}</title>\n<defs>{defs}</defs>\n{body}\n</svg>\n',
        encoding='utf-8',
    )


# Font


def load_font(weight: int) -> TTFont:
    return instantiateVariableFont(TTFont(FONT_PATH), {'wght': weight, 'wdth': 100})


def glyph_shape(font: TTFont, name: str) -> BaseGeometry:
    """Flatten a glyph with one outer ring into a polygon."""
    glyphs = font.getGlyphSet()
    pen = DecomposingRecordingPen(glyphs)
    glyphs[name].draw(pen)
    t = np.linspace(0, 1, 40)[1:]
    rings: list[BaseGeometry] = []
    points = []
    for operation, arguments in pen.value:
        match operation:
            case 'moveTo':
                points = [arguments[0]]
            case 'lineTo':
                points.append(arguments[0])
            case 'qCurveTo':
                for control, end in decomposeQuadraticSegment(arguments):
                    curve = (
                        np.outer((1 - t) ** 2, points[-1])
                        + np.outer(2 * t * (1 - t), control)
                        + np.outer(t * t, end)
                    )
                    points += curve.tolist()
            case 'closePath':
                rings.append(grow(Polygon(points), 0))
            case _:
                msg = f'Unexpected pen operation: {operation}'
                raise ValueError(msg)
    outer, *holes = sorted(rings, key=lambda ring: ring.area, reverse=True)
    return outer.difference(unary_union(holes))


# Letter shapes


def chubby_oval(radius_x: float, radius_y: float) -> BaseGeometry:
    """Make an ellipse with slightly squarish sides."""
    angles: Floats = np.linspace(0, 2 * np.pi, 720, endpoint=False)
    power = 2 / 2.25

    def bulge(values: Floats) -> Floats:
        return np.sign(values) * np.abs(values) ** power

    return Polygon(
        np.column_stack(
            (
                radius_x * bulge(np.cos(angles)),
                radius_y * bulge(np.sin(angles)),
            )
        )
    )


def make_head() -> BaseGeometry:
    face = chubby_oval(HEAD_WIDTH, HEAD_HEIGHT)

    def ear(side: int) -> BaseGeometry:
        tip = grow(Point(side * 127, -168), 27)
        outside = Polygon(
            [
                (side * 254, -336),
                (0, 0),
                (side * 600, 0),
                (side * 600, -336),
            ]
        )
        # The outer edge is a tangent, so it runs into the cheek without a kink
        outer = unary_union([tip, face]).convex_hull.intersection(outside)
        inner = unary_union([tip, grow(Point(side * 95, -40), 78)]).convex_hull
        return unary_union([tip, outer, inner])

    return round_corners(unary_union([face, ear(-1), ear(1)]), concave=12, convex=8)


def make_inner_ear(side: int) -> BaseGeometry:
    corners = [(side * 127, -160), (side * 140, -108), (side * 98, -128)]
    return grow(Polygon(corners), 9)


def make_tail() -> tuple[BaseGeometry, BaseGeometry]:
    """Return the tail and the part of it that has the tip's color."""
    width = 60
    left = HEAD_WIDTH - width / 2 - 13
    radius = 53
    bend = 200
    middle = left + radius
    right = left + 2 * radius
    tail = stroke(
        [
            (left, 0),
            *arc((middle, bend), radius, 180, 0),
            *arc((right - 140, bend), 140, 0, -9, 30),
        ],
        width,
    )
    tip_area = Polygon(
        [
            (middle + 8, bend),
            (middle + 30, bend + 130),
            (left + 400, bend + 130),
            (left + 400, bend - 150),
            (middle + 8, bend - 150),
        ]
    )
    return tail, tail.intersection(tip_area)


def make_e() -> BaseGeometry:
    """Take Fredoka's own e, so its stroke is even and matches the tagline."""
    font = load_font(500)
    coordinates = font['glyf']['e'].coordinates
    # Slim the crossbar, whose edges are at these heights
    slimmer = {200: 209, 271: 265}
    for index, (x, y) in enumerate(coordinates):
        coordinates[index] = (x, slimmer.get(y, y))

    glyph = glyph_shape(font, 'e')
    left, bottom, right, top = glyph.bounds
    scale = (2 * HEAD_HEIGHT + 6) / (top - bottom)
    centered = affinity.translate(glyph, -(left + right) / 2, -bottom)
    upright = affinity.scale(centered, scale, -scale, origin=(0, 0))
    return round_corners(
        affinity.translate(upright, 0, HEAD_HEIGHT + 3), concave=7, convex=10
    )


def make_f() -> BaseGeometry:
    width = 66
    stem = [(0, HEAD_HEIGHT - width / 2), *arc((70, -140), 70, 180, 292)]
    crossbar = [(-46, -80), (66, -80)]
    return round_corners(
        unary_union([stroke(stem, width), stroke(crossbar, 54)]), concave=18, convex=8
    )


HEAD = make_head()
TAIL, TAIL_TIP = make_tail()
CAT = unary_union([HEAD, TAIL])
LETTER_E = make_e()
LETTER_F = make_f()


# Artwork


@dataclass(frozen=True, slots=True)
class Coat:
    body: str
    shade: str
    tail: str
    tail_tip: str
    left_ear: str
    cheeks: str
    markings: tuple[tuple[BaseGeometry, str], ...]


def make_stripes() -> BaseGeometry:
    stripes = ((-36, -112), (0, -96), (36, -112))
    return unary_union(
        [
            HEAD.intersection(stroke([(x, -200), (x, bottom)], 18))
            for x, bottom in stripes
        ]
    )


CALICO = Coat(
    body=CREAM_FILL,
    shade='#ffcf9e',
    tail='#fff0d2',
    tail_tip='#ff86bb',
    left_ear='#ff9fc6',
    cheeks=(
        '<g fill="#ff8fb8" opacity=".8">'
        f'{ellipse(-128, 56, 29, 18)}{ellipse(128, 56, 29, 18)}</g>'
    ),
    markings=((HEAD.intersection(oval(132, -128, 112, 94)), PINK_FILL),),
)
TABBY = Coat(
    body=PINK_FILL,
    shade='#d93f8c',
    tail='#ff92c4',
    tail_tip=CREAM,
    left_ear=CREAM,
    cheeks=(
        '<g fill="#ff5fa3" opacity=".75">'
        f'{ellipse(-130, 54, 28, 17)}{ellipse(130, 54, 28, 17)}</g>'
    ),
    markings=(
        (HEAD.intersection(oval(0, 112, 112, 84)), CREAM),
        (make_stripes(), CREAM),
    ),
)


def open_eye(x: int) -> str:
    eye = oval(x, 4, 30, 37)
    glow = grow(eye, -5).difference(oval(x, -9, 38, 34))
    return (
        path(eye, INK)
        + path(glow, EYE_GLOW)
        + f'<circle cx="{x + 9}" cy="-10" r="12" fill="{WHITE}"/>'
        + f'<circle cx="{x - 11}" cy="13" r="5.5" fill="{WHITE}"/>'
    )


def happy_eye(x: int) -> str:
    return line(f'M{x - 28} 14A28 28 0 0 1 {x + 28} 14', 15, INK)


def draw_cat(coat: Coat, eye: Callable[[int], str]) -> str:
    chin = HEAD.difference(oval(0, -42, 226, 168)).intersection(box(-300, 0, 300, 300))
    nose = grow(Polygon([(-12, 38), (12, 38), (0, 48)]), 6)
    return ''.join(
        (
            outlined(TAIL, coat.tail),
            path(TAIL_TIP, coat.tail_tip),
            outlined(HEAD, coat.body),
            path(chin, coat.shade, 'opacity=".28"'),
            *starmap(path, coat.markings),
            path(make_inner_ear(-1), coat.left_ear),
            path(make_inner_ear(1), CREAM),
            coat.cheeks,
            eye(-84),
            eye(84),
            path(nose, '#ff5f9f'),
            line('M-42 62A21 21 0 0 0 0 62A21 21 0 0 0 42 62', 12, INK),
            line('M-157 -16C-155 -34 -150 -48 -143 -60', 13, WHITE, 0.9),
        )
    )


def draw_e() -> str:
    """Draw the e with a highlight that follows its outer edge."""
    inset = 22
    left, top, right, bottom = LETTER_E.bounds
    center_x, center_y = (left + right) / 2, (top + bottom) / 2
    (hull,) = polygons(LETTER_E.convex_hull)
    outside = hull.exterior
    filled = unary_union([Polygon(part.exterior) for part in polygons(LETTER_E)])
    (inner,) = polygons(grow(filled, -inset))
    edge = inner.exterior

    def is_lit(x: float, y: float) -> bool:
        angle = math.degrees(math.atan2(y - center_y, x - center_x)) % 360
        return 192 <= angle <= 228 and outside.distance(Point(x, y)) < inset + 3

    points = [
        edge.interpolate(index / 600, normalized=True).coords[0] for index in range(600)
    ]
    lit = sorted(
        ((x, y) for x, y in points if is_lit(x, y)), key=lambda point: -point[1]
    )
    data = 'M' + 'L'.join(f'{x:.1f} {y:.1f}' for x, y in lit)
    return outlined(LETTER_E, PINK_FILL) + line(data, 13, WHITE, 0.9)


def draw_f() -> str:
    highlight = line('M-15 -116V-140A85 85 0 0 1 9 -199', 13, WHITE, 0.9)
    return outlined(LETTER_F, PINK_FILL) + highlight


def draw_bubble(x: int, y: int, radius: int) -> str:
    highlight = ''
    if radius > 20:
        inner = radius * 0.76
        start, end = (
            '{:.2f} {:.2f}'.format(*polar(inner, angle)) for angle in (200, 240)
        )
        data = f'M{start}A{inner:.2f} {inner:.2f} 0 0 1 {end}'
        highlight = line(data, round(radius * 0.1, 2), WHITE, 0.85)
    return (
        f'<g transform="translate({x} {y})">'
        f'<circle r="{radius}" fill="url(#bub)"/>{highlight}</g>'
    )


def draw_paw(x: int, y: int, angle: int, scale: float) -> str:
    return (
        f'<g transform="translate({x} {y}) rotate({angle}) scale({scale})"'
        f' fill="{WHITE}" opacity=".6">{PAW_SHAPE}</g>'
    )


def draw_sparkle(x: int, y: int, scale: float) -> str:
    return (
        f'<path transform="translate({x} {y}) scale({scale})" d="{SPARKLE_SHAPE}"'
        f' fill="{WHITE}" stroke="{WHITE}" stroke-width="5" stroke-linejoin="round"/>'
    )


# Layout


def average_gap(left: BaseGeometry, right: BaseGeometry) -> float:
    """Measure the visible space between two shapes, capping deep hollows."""

    def extent(shape: BaseGeometry, y: int) -> Coord:
        bounds = shape.intersection(LineString([(-900, y), (900, y)])).bounds
        return bounds[0], bounds[2]

    gaps: Floats = np.array(
        [
            extent(right, y)[0] - extent(left, y)[1]
            for y in range(6 - HEAD_HEIGHT, HEAD_HEIGHT - 6, 4)
        ]
    )
    return float(np.mean(np.minimum(gaps, gaps.min() + 45)))


def closest_offset(left: BaseGeometry, right: BaseGeometry) -> float:
    """Find how near `right` can be without the borders getting too close."""
    low, high = 150.0, 900.0
    for _ in range(40):
        middle = (low + high) / 2
        if left.distance(affinity.translate(right, middle)) >= MIN_LETTER_GAP:
            high = middle
        else:
            low = middle
    return high


def space_letters(letters: Sequence[BaseGeometry]) -> list[float]:
    """Place letters so that the space between them looks the same."""
    neighbors = [
        (closest_offset(left, right), average_gap(left, right))
        for left, right in pairwise(letters)
    ]
    target = max(offset + gap for offset, gap in neighbors)
    positions = [0.0]
    for _, gap in neighbors:
        positions.append(positions[-1] + target - gap)
    return positions


@dataclass(frozen=True, slots=True)
class Word:
    """The four letters, scaled to the banner and centered at the top."""

    svg: str
    left: float
    top: float
    width: float


def draw_word(top: float) -> Word:
    letters = [CAT, CAT, LETTER_E, LETTER_F]
    drawings = [
        draw_cat(CALICO, open_eye),
        draw_cat(TABBY, happy_eye),
        draw_e(),
        draw_f(),
    ]
    positions = space_letters(letters)
    left, upper, right, lower = unary_union(
        [
            affinity.translate(grow(letter, BORDER), x)
            for letter, x in zip(letters, positions, strict=True)
        ]
    ).bounds
    scale = WORD_HEIGHT / (lower - upper)
    content = ''.join(
        place(sticker(letter) + drawing, x, 0, 1)
        for letter, drawing, x in zip(letters, drawings, positions, strict=True)
    )
    x = BANNER_WIDTH / 2 - scale * (left + right) / 2
    width = scale * (right - left)
    return Word(
        svg=place(content, x, top - scale * upper, scale),
        left=(BANNER_WIDTH - width) / 2,
        top=top,
        width=width,
    )


class Tagline:
    """The tagline as glyph outlines, positioned by its visible edges."""

    def __init__(self) -> None:
        font = load_font(600)
        glyphs = font.getGlyphSet()
        names = font.getBestCmap() or {}
        self.scale = TAGLINE_SIZE / UNITS_PER_EM
        self.glyphs: list[tuple[float, str]] = []
        boxes: list[tuple[float, float, float, float]] = []
        x = 0.0
        for character in TAGLINE:
            glyph = glyphs[names[ord(character)]]
            bounds_pen = BoundsPen(glyphs)
            glyph.draw(bounds_pen)
            if bounds_pen.bounds:
                left, bottom, right, top = (
                    value * self.scale for value in bounds_pen.bounds
                )
                boxes.append((x + left, -top, x + right, -bottom))
                path_pen = SVGPathPen(glyphs, lambda value: f'{value:.0f}')
                glyph.draw(path_pen)
                self.glyphs.append((x, path_pen.getCommands()))
            # Tuck the next letter under the F
            kerning = 0.06 * UNITS_PER_EM if character == 'F' else 0
            x += (glyph.width - kerning) * self.scale
        lefts, tops, rights, bottoms = zip(*boxes, strict=True)
        self.center = (min(lefts) + max(rights)) / 2
        self.top = min(tops)
        self.height = max(bottoms) - self.top

    def draw(self, top: float, *, edge: bool = False) -> str:
        """Draw the tagline, or the white edge that goes behind it."""
        attributes = ''
        if edge:
            width = 2 * TAGLINE_EDGE / self.scale
            attributes = (
                f' stroke="{WHITE}" stroke-width="{width:.1f}" stroke-linejoin="round"'
            )
        glyphs = ''.join(
            f'<path transform="translate({BANNER_WIDTH / 2 - self.center + x:.2f}'
            f' {top - self.top:.2f}) scale({self.scale:.4f} {-self.scale:.4f})"'
            f'{attributes} d="{data}"/>'
            for x, data in self.glyphs
        )
        return f'<g fill="{WHITE if edge else INK}">{glyphs}</g>'


def draw_backdrop() -> str:
    decorations: Iterable[str] = (
        *starmap(draw_bubble, BUBBLES),
        *starmap(draw_paw, PAWS),
        *starmap(draw_sparkle, SPARKLES),
    )
    return (
        '<g clip-path="url(#card)">'
        f'<rect width="{BANNER_WIDTH}" height="{BANNER_HEIGHT}" fill="url(#bg)"/>'
        f'{"".join(decorations)}</g>'
    )


BACKDROP_FILLS = (
    '<linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">'
    f'{stops("#ffcfe2", "#d9ccff")}</linearGradient>'
    '<radialGradient id="bub" cx=".5" cy=".5" r=".5">'
    '<stop offset=".55" stop-color="#fff" stop-opacity=".22"/>'
    '<stop offset="1" stop-color="#fff" stop-opacity=".5"/></radialGradient>'
    '<clipPath id="card">'
    f'<rect width="{BANNER_WIDTH}" height="{BANNER_HEIGHT}" rx="44"/></clipPath>'
)


# Files


def write_icon() -> None:
    left, top, right, bottom = grow(CAT, BORDER).bounds
    scale = ICON_CONTENT / max(right - left, bottom - top)
    icon = place(
        sticker(CAT) + draw_cat(TABBY, open_eye),
        ICON_SIZE / 2 - scale * (left + right) / 2,
        ICON_SIZE / 2 - scale * (top + bottom) / 2,
        scale,
    )
    write_svg('icon', (ICON_SIZE, ICON_SIZE), icon, title='qqef')


def write_logo(name: str, word: Word, content: str, bottom: float) -> None:
    """Write the logo on a transparent background, cropped to its content."""
    left = word.left - LOGO_PADDING
    top = word.top - LOGO_PADDING
    size = (
        math.ceil(word.width + 2 * LOGO_PADDING),
        math.ceil(bottom + LOGO_PADDING - top),
    )
    body = f'<g transform="translate({-left:.2f} {-top:.2f})">{content}</g>'
    write_svg(name, size, body)


def main() -> None:
    tagline = Tagline()
    # The same space above the word, above the tagline and below it
    margin = (BANNER_HEIGHT - WORD_HEIGHT - tagline.height) / 3
    tagline_top = BANNER_HEIGHT - margin - tagline.height
    word = draw_word(margin)
    text = tagline.draw(tagline_top)

    write_icon()
    write_svg(
        'banner',
        (BANNER_WIDTH, BANNER_HEIGHT),
        f'{draw_backdrop()}\n{word.svg}\n{text}',
        defs=FILLS + BACKDROP_FILLS,
    )
    write_logo('logo', word, word.svg, margin + WORD_HEIGHT)
    write_logo(
        'logo-text',
        word,
        word.svg + tagline.draw(tagline_top, edge=True) + text,
        BANNER_HEIGHT - margin + TAGLINE_EDGE,
    )


if __name__ == '__main__':
    main()
