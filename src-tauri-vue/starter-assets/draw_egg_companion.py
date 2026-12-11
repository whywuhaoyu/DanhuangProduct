"""项目原创示例桌宠的图集源。运行此脚本可重绘 PNG。"""

from pathlib import Path

from PIL import Image, ImageDraw

OUTLINE = "#552b31"
BODY = "#ffd25f"
SHADE = "#e79c3d"
LIGHT = "#fff09b"
SHELL = "#fff7de"
SHELL_SHADE = "#f0cab0"
CHEEK = "#ed915a"


def draw_frame(*, lift=0, squash=0, stride=None, wave=None, blink=False, mirror=False):
    """画一个 48×52 的原始像素帧，后续统一按 4 倍放大。"""
    frame = Image.new("RGBA", (48, 52))
    draw = ImageDraw.Draw(frame)
    bx = 1 if stride is not None else 0
    by = -lift
    feet = [(-2, 0), (2, 0)] if stride is None else [stride, (-stride[0], stride[1] - 1)]
    for x, (dx, dy) in zip((16, 31), feet):
        dx += bx
        dy += by
        draw.rounded_rectangle((x - 4 + dx, 37 + dy, x + 4 + dx, 44 + dy), 3, fill=OUTLINE)
        draw.rounded_rectangle((x - 3 + dx, 38 + dy, x + 3 + dx, 43 + dy), 2, fill=SHADE)
        draw.line((x - 2 + dx, 40 + dy, x + 2 + dx, 40 + dy), fill=LIGHT)

    arms = [(9, 30 - (stride or (0, 0))[0] // 2), (39, 30 + (stride or (0, 0))[0] // 2)]
    if wave is not None:
        arms[1] = wave
    for end_x, end_y in arms:
        anchor_x = 12 if end_x < 24 else 36
        draw.line((anchor_x + bx, 32 + by, end_x, end_y + by), fill=OUTLINE, width=5)
        draw.ellipse((end_x - 3, end_y + by - 3, end_x + 3, end_y + by + 3), fill=OUTLINE)
        draw.line((anchor_x + bx, 32 + by, end_x, end_y + by), fill=BODY, width=2)
        draw.ellipse((end_x - 2, end_y + by - 2, end_x + 2, end_y + by + 2), fill=LIGHT)

    draw.ellipse((10 + bx - squash, 9 + by + squash, 37 + bx + squash, 41 + by), fill=OUTLINE)
    draw.ellipse((11 + bx - squash, 10 + by + squash, 36 + bx + squash, 40 + by), fill=SHADE)
    draw.ellipse((12 + bx - squash, 11 + by + squash, 34 + bx + squash, 37 + by), fill=BODY)
    draw.line((17 + bx, 16 + by + squash, 20 + bx, 14 + by + squash), fill=LIGHT, width=2)
    draw.rectangle((21 + bx, 7 + by + squash, 25 + bx, 11 + by + squash), fill=OUTLINE)
    draw.rectangle((22 + bx, 7 + by + squash, 24 + bx, 10 + by + squash), fill=SHADE)

    y = 25 + by + squash
    for eye_x in (20 + bx, 28 + bx):
        if blink:
            draw.line((eye_x - 1, y + 2, eye_x + 1, y + 2), fill=OUTLINE)
        else:
            draw.rounded_rectangle((eye_x - 1, y, eye_x + 1, y + 4), 1, fill=OUTLINE)
            draw.point((eye_x, y + 1), fill=SHELL)
    draw.ellipse((15 + bx, y + 4, 18 + bx, y + 5), fill=CHEEK)
    draw.ellipse((30 + bx, y + 4, 33 + bx, y + 5), fill=CHEEK)
    draw.line((22 + bx, y + 5, 23 + bx, y + 6, 25 + bx, y + 6, 26 + bx, y + 5), fill=OUTLINE)

    crack = [(12 + bx, 34 + by), (17 + bx, 36 + by), (20 + bx, 33 + by),
             (24 + bx, 36 + by), (29 + bx, 34 + by), (34 + bx, 35 + by),
             (32 + bx, 39 + by), (28 + bx, 41 + by), (18 + bx, 41 + by),
             (14 + bx, 39 + by)]
    draw.polygon(crack, fill=SHELL, outline=OUTLINE)
    draw.line((18 + bx, 39 + by, 27 + bx, 39 + by), fill=SHELL_SHADE)
    if mirror:
        frame = frame.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
    return frame.resize((192, 208), Image.Resampling.NEAREST)


def write_atlas():
    # 行序与 runtime::atlas_action 一致。其余动作保留透明，避免虚报已完成。
    motion = [(-5, 1), (-3, 2), (0, 3), (3, 2), (5, 1), (3, 0), (0, 1), (-3, 0)]
    rows = [
        [draw_frame(squash=squash, blink=blink) for squash, blink in [(0, False), (1, False), (2, False), (2, True), (1, False), (0, True)]],
        [draw_frame(lift=lift, stride=stride) for lift, stride in zip((0, 1, 2, 1, 0, 1, 2, 1), motion)],
        [draw_frame(lift=lift, stride=stride, mirror=True) for lift, stride in zip((0, 1, 2, 1, 0, 1, 2, 1), motion)],
        [draw_frame(wave=pose) for pose in [(40, 24), (39, 18), (35, 17), (40, 20)]],
        [draw_frame(lift=lift, squash=squash) for lift, squash in [(0, 3), (5, 0), (8, 0), (4, 0), (0, 2)]],
    ]
    atlas = Image.new("RGBA", (192 * 8, 208 * 9))
    for row, frames in enumerate(rows):
        for column, frame in enumerate(frames):
            atlas.paste(frame, (column * 192, row * 208))
    atlas.save(Path(__file__).with_name("egg-companion.png"), optimize=True)
    rows[0][0].save(Path(__file__).with_name("egg-portrait.png"), optimize=True)


if __name__ == "__main__":
    write_atlas()
