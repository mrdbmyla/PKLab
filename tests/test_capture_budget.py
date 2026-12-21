import sys
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
try:
    import coop_spectator as video
except ModuleNotFoundError as error:
    if error.name != "PIL":
        raise
    with patch.dict(sys.modules, {"PIL": Mock()}):
        import coop_spectator as video


class CaptureBudget(unittest.TestCase):
    def run_capture(self, limits):
        marker = object()
        starts, attempts = [], []
        now = 100.0

        def wait(seconds):
            nonlocal now
            now += seconds

        def save(output, fmt, quality, subsampling):
            attempts[-1].append(quality)
            output.write(b"x" * (1 if quality <= limits[len(starts) - 1] else video.VIDEO_LIMIT + 1))

        def capture():
            starts.append(now)
            attempts.append([])
            if len(starts) == 1:
                wait(0.06)
            if len(starts) == len(limits):
                spectator.closed = True
            image = Mock()
            image.getextrema.return_value = [(0, 255)]
            image.save.side_effect = save
            return image

        spectator = video.BattleSpectator(None, None, None, None, lambda: marker, capture)
        spectator.receivers.add("viewer")
        with patch.object(video.time, "perf_counter", lambda: now), patch.object(video.time, "sleep", wait):
            spectator._capture_frames(marker)
        return starts, attempts

    def test_strict_frame_interval_even_after_slow_frame(self):
        starts, _ = self.run_capture([95] * 5)
        self.assertEqual(video.VIDEO_INTERVAL, 1 / 30)
        self.assertEqual(len(starts), 5)
        self.assertTrue(all(b - a >= 1 / 30 - 1e-9 for a, b in zip(starts, starts[1:])))

    def test_reuse_quality_and_fallback_per_stream(self):
        _, attempts = self.run_capture([80, 80, 65, 65])
        self.assertEqual(attempts, [[95, 87, 80], [80], [80, 65], [65]])
        self.assertEqual(self.run_capture([95])[1], [[95]])
