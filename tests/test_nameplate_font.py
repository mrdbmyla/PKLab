import ctypes
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

import numpy
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "app"))
import bw2_coop_nameplate as plate

FONT = ROOT / "data" / "fonts" / "Jersey10-Regular.ttf"


def mock_smooth(name, color):
    font = ImageFont.truetype(str(FONT), 18)
    stroke = 2
    box = font.getbbox(name, stroke_width=stroke)
    pad = 3 * stroke + 2
    w, h = box[2] - box[0] + 2 * pad, box[3] - box[1] + 2 * pad
    o = (pad - box[0], pad - box[1])
    shadow = Image.new("RGBA", (w, h))
    ImageDraw.Draw(shadow).text((o[0], o[1] + stroke), name, font=font, fill=(0, 0, 0, 150),
                                stroke_width=stroke, stroke_fill=(0, 0, 0, 150))
    shadow = shadow.filter(ImageFilter.GaussianBlur(max(.6, stroke * .8)))
    text = Image.new("RGBA", (w, h))
    ImageDraw.Draw(text).text(o, name, font=font, fill=(*color, 255),
                              stroke_width=stroke, stroke_fill=(28, 32, 46, 255))
    return Image.alpha_composite(shadow, text)


def trimmed(image):
    return numpy.asarray(image.crop(image.getchannel("A").getbbox()))


class FontFiles(unittest.TestCase):
    def test_font_and_license_are_shipped_in_data(self):
        self.assertGreater(FONT.stat().st_size, 10000)
        self.assertIn("SIL Open Font License", (FONT.parent / "OFL.txt").read_text(encoding="utf-8"))

    def test_missing_font_gives_none(self):
        self.assertIsNone(plate.plain_name_font(ROOT / "data" / "fonts" / "absent.ttf"))
        self.assertIsNotNone(plate.plain_name_font())


class PlainNameRendering(unittest.TestCase):
    def test_coverage_is_cached_per_font_and_label(self):
        first = Mock(wraps=self.font)
        second = Mock(wraps=self.font)
        self.assertTrue(plate.plain_name_covers(first, "Éva"))
        count = first.getmask.call_count
        self.assertTrue(plate.plain_name_covers(first, "Éva"))
        self.assertEqual(first.getmask.call_count, count)
        self.assertFalse(plate.plain_name_covers(first, "東京"))
        self.assertTrue(plate.plain_name_covers(second, "Éva"))
        self.assertGreater(second.getmask.call_count, 0)

    def setUp(self):
        self.font = plate.plain_name_font()

    def test_matches_the_chosen_mockup(self):
        for name, color in (("Mourad", (246, 245, 240)), ("gaby", (120, 200, 90))):
            image = plate.render_plain_name(name, color, self.font)
            self.assertEqual(image.mode, "RGBA")
            self.assertTrue(numpy.array_equal(trimmed(image), trimmed(mock_smooth(name, color))), name)

    def test_height_does_not_depend_on_the_name(self):
        heights = {plate.render_plain_name(name, (246, 245, 240), self.font).height for name in ("Mourad", "gj", "ÉÀ", "x")}
        self.assertEqual(len(heights), 1)

    def test_long_name_is_shortened_with_ellipsis(self):
        image = plate.render_plain_name("W" * 24, (246, 245, 240), self.font, 120)
        self.assertLessEqual(image.width, 120)
        self.assertGreater(image.width, 80)

    def test_edges_are_transparent_and_colors_exact(self):
        image = plate.render_plain_name("Mourad", (246, 245, 240), self.font)
        pixels = numpy.asarray(image)
        self.assertEqual(pixels[0, 0, 3], 0)
        self.assertEqual(pixels[-1, -1, 3], 0)
        self.assertTrue(((pixels == (246, 245, 240, 255)).all(axis=2)).any())
        self.assertTrue(((pixels == (28, 32, 46, 255)).all(axis=2)).any())
        partial = pixels[(pixels[..., 3] > 0) & (pixels[..., 3] < 255)]
        self.assertGreater(len(partial), 0)

    def test_premultiplied_bgra(self):
        image = Image.new("RGBA", (2, 1))
        image.putpixel((0, 0), (200, 100, 50, 128))
        image.putpixel((1, 0), (10, 20, 30, 255))
        self.assertEqual(plate.premultiplied_bgra(image), bytes((25, 50, 100, 128, 30, 20, 10, 255)))


def fake_nameplate():
    nameplate = object.__new__(plate.PartnerNameplate)
    constants = SimpleNamespace(WS_EX_LAYERED=0x80000, WS_EX_TRANSPARENT=0x20, WS_EX_TOOLWINDOW=0x80,
                                WS_POPUP=0x80000000, LWA_ALPHA=2, LWA_COLORKEY=1, GWL_EXSTYLE=-20,
                                SWP_NOACTIVATE=0x10, SWP_SHOWWINDOW=0x40, SW_HIDE=0, HWND_TOP=0,
                                NONANTIALIASED_QUALITY=3)
    win = Mock()
    win.IsWindow.return_value = True
    win.IsWindowVisible.return_value = True
    win.IsIconic.return_value = False
    win.GetClientRect.return_value = (0, 0, 512, 384)
    win.ClientToScreen.return_value = (100, 100)
    win.GetWindowLong.return_value = constants.WS_EX_TRANSPARENT
    win.CreateWindowEx.side_effect = [11, 12, 13]
    win.GetTextExtentPoint32.return_value = (40, 15)
    nameplate.api = SimpleNamespace(RGB=lambda r, g, b: r | g << 8 | b << 16)
    nameplate.win, nameplate.constants = win, constants
    nameplate.instance, nameplate.class_name = 1, "PKLabCoopNameplate1"
    nameplate.settings, nameplate.on_talk, nameplate.hwnd, nameplate.bounds = {}, None, None, None
    nameplate.battle_body, nameplate.visible, nameplate.label, nameplate.appearance = None, False, "", None
    nameplate.font = None
    nameplate._game_viewport = lambda canvas: (canvas, 0)
    nameplate._top_screen = lambda width, height: (0, 0, 512, 384)
    nameplate._top_matrix = lambda width, height: None
    nameplate._stack = lambda owner: (0, True)
    nameplate._present = Mock(return_value=True)
    return nameplate, win


class SmoothWindow(unittest.TestCase):
    def test_present_cleans_up_in_order_on_exceptions(self):
        pixels = ctypes.create_string_buffer(4)

        def dib(dc, header, mode, bits, section, offset):
            ctypes.cast(bits, ctypes.POINTER(ctypes.c_void_p))[0] = ctypes.addressof(pixels)
            return 3

        for fail in ("CreateDIBSection", "UpdateLayeredWindow"):
            api = Mock()
            api.GetDC.return_value = 1
            api.CreateCompatibleDC.return_value = 2
            api.CreateDIBSection.side_effect = dib
            api.SelectObject.return_value = 4
            getattr(api, fail).side_effect = OSError(fail)
            obj, _ = fake_nameplate()
            with patch("coop_ds_walk._gdi", return_value=(api, api)), self.assertRaises(OSError):
                plate.PartnerNameplate._present(obj, Image.new("RGBA", (1, 1)), (0, 0, 1, 1))
            cleanup = [("DeleteDC", (2,)), ("ReleaseDC", (None, 1))]
            if fail == "UpdateLayeredWindow":
                cleanup[:0] = [("SelectObject", (2, 4)), ("DeleteObject", (3,))]
            self.assertEqual([(c[0], c.args) for c in api.method_calls[-len(cleanup):]], cleanup)

    def test_plain_name_uses_per_pixel_alpha(self):
        nameplate, win = fake_nameplate()
        nameplate.show(1, 2, (0.5, 0.5), "Mourad", 1, 0, plain_name=True)
        win.SetLayeredWindowAttributes.assert_not_called()
        win.InvalidateRect.assert_not_called()
        image, bounds = nameplate._present.call_args.args
        self.assertEqual(image.size, bounds[2:])
        self.assertEqual(bounds, nameplate.bounds)
        cap, _, unit, badge_height, gap = nameplate.appearance
        pixels = numpy.asarray(image)
        self.assertEqual(tuple(pixels[badge_height + gap, image.width // 2]), (*plate.CAP_COLORS[1], 255))
        self.assertFalse(((pixels[..., :3] == (255, 0, 255)).all(axis=2) & (pixels[..., 3] > 0)).any())
        nameplate._present.reset_mock()
        nameplate.show(1, 2, (0.5, 0.5), "Mourad", 1, 0, plain_name=True)
        nameplate._present.assert_not_called()
        nameplate.show(1, 2, (0.5, 0.5), "Mourad", 1, 0, plain_name=True, battle_frame=3)
        image, bounds = nameplate._present.call_args.args
        self.assertEqual(image.size, bounds[2:])
        self.assertEqual(tuple(numpy.asarray(image)[6 * unit, image.width // 2]), (255, 255, 250, 255))

    def test_badge_mode_keeps_the_color_key_window(self):
        nameplate, win = fake_nameplate()
        nameplate.show(1, 2, (0.5, 0.5), "Mourad", 1, 0)
        win.SetLayeredWindowAttributes.assert_called_once()
        win.InvalidateRect.assert_called()
        nameplate._present.assert_not_called()

    def test_switching_style_recreates_the_window(self):
        nameplate, win = fake_nameplate()
        nameplate.show(1, 2, (0.5, 0.5), "Mourad", plain_name=True)
        self.assertEqual(nameplate.hwnd, 11)
        nameplate.show(1, 2, (0.5, 0.5), "Mourad")
        win.DestroyWindow.assert_called_once_with(11)
        self.assertEqual(nameplate.hwnd, 12)
        win.SetLayeredWindowAttributes.assert_called_once()

    def test_missing_font_falls_back_to_gdi(self):
        nameplate, win = fake_nameplate()
        original = plate.plain_name_font
        plate.plain_name_font = lambda path=None: None
        try:
            nameplate.show(1, 2, (0.5, 0.5), "Mourad", plain_name=True)
        finally:
            plate.plain_name_font = original
        win.SetLayeredWindowAttributes.assert_called_once()
        nameplate._present.assert_not_called()
        win.InvalidateRect.assert_called()

    def test_failed_present_falls_back_to_gdi(self):
        nameplate, win = fake_nameplate()
        nameplate._present.return_value = False
        nameplate.show(1, 2, (0.5, 0.5), "Mourad", plain_name=True)
        nameplate.show(1, 2, (0.5, 0.5), "Mourad", plain_name=True)
        win.DestroyWindow.assert_called_once_with(11)
        self.assertEqual(nameplate.hwnd, 12)
        win.SetLayeredWindowAttributes.assert_called_once()


if __name__ == "__main__":
    unittest.main()
