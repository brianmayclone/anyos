"""Check the visual and JavaScript assertions without booting a guest."""
import io
import unittest
from unittest.mock import Mock, call, patch

from PIL import Image

import axe_webview as web


class WebViewTest(unittest.TestCase):
    def test_partial_service_exit(self):
        guest = Mock()
        old = b"spawn: '/System/bin/webview' -> T7\n"
        start = b"spawn: '/System/bin/webview' -> T42\n"
        partial = b"lxe exit: tid=42 parent=7 code=0"
        guest.log.open.return_value = io.BytesIO(old + start + partial)
        web.wait_service_exit(guest, len(old))
        guest.wait.assert_called_once()
        pattern = guest.wait.call_args.args[0]
        self.assertNotRegex(partial, pattern)
        self.assertRegex(partial + b" waiter=0", pattern)
        guest.wait.reset_mock()
        guest.log.open.return_value = io.BytesIO(old + start + partial + b" waiter=0")
        web.wait_service_exit(guest, len(old))
        guest.wait.assert_not_called()

    def test_offline_teardown(self):
        start = b"spawn: '/System/bin/webview' -> T42\n"
        ready = b"AXE_WINDOW_READY\n"
        close = b"AXE_WINDOW_CLOSED 0\n"
        exit_line = b"lxe exit: tid=42 parent=7 code=0 waiter=0\n"
        for expected in (web.TITLES, web.ENCODED, web.PAGING, web.RESIZE, web.CLEAR, web.POSITION, web.NESTED):
            callbacks = b"\n".join(expected) + b"\n"
            prefix = start + ready + callbacks
            for ending in (close + exit_line, exit_line + close):
                self.assertEqual(web.verify_offline(prefix + ending, expected), 42)
            for bad in (prefix + close, prefix + close + exit_line.replace(b"42", b"43"),
                        prefix + exit_line + close.rstrip(),
                        prefix + exit_line + b"AXE_WINDOW_CLOSED 01\n",
                        prefix + close + exit_line.split(b" waiter")[0],
                        prefix + close + exit_line + b"WEBVIEW_FAILED",
                        prefix + close + callbacks + exit_line,
                        start + ready + close + callbacks + exit_line,
                        callbacks + start + ready + close + exit_line):
                with self.assertRaises(RuntimeError):
                    web.verify_offline(bad, expected)

    def test_cleared_page_requires_full_desktop(self):
        for size in ((1, 1), (1023, 768), (1024, 767), (1025, 768)):
            with self.subTest(size=size):
                self.assertFalse(web.cleared_page(Image.new("RGB", size)))

    def test_cleared_page(self):
        image = Image.new("RGB", (1024, 768), "blue")
        for color in ("black", "white"):
            image.paste(color, (302, 65, 702, 365))
            self.assertTrue(web.cleared_page(image))
            image.putpixel((701, 364), web.YELLOW)
            self.assertFalse(web.cleared_page(image))
        image.paste(web.YELLOW, (302, 65, 702, 365))
        self.assertFalse(web.cleared_page(image))

    def test_page_resize(self):
        guest = Mock()
        centers = [(401, 94), (401, 111), (401, 194), (401, 294), (401, 94)]
        with patch.object(web, "pointer"), patch.object(web, "wait_button") as button:
            guest.wait.side_effect = web.RESIZE[1::2]
            button.side_effect = centers
            web.exercise_page_resize(guest, None)
            self.assertEqual([c.kwargs["height"] for c in button.call_args_list],
                             [317, 317, 400, 400, 400])
            for index in (2, 3):
                stale = centers.copy()
                stale[index] = (401, stale[index][1] - 83)
                guest.wait.side_effect = web.RESIZE[1::2]
                button.side_effect = stale
                with self.assertRaisesRegex(RuntimeError, f"resize step {index}"):
                    web.exercise_page_resize(guest, None)

    def test_viewport_height(self):
        for height in (317, 400):
            image = Image.new("RGB", (1024, 768))
            image.paste("white", (302, 65, 702, 65 + height))
            for delta in (-1, 0, 1):
                self.assertEqual(web.initial_size(image, height + delta), delta == 0)

    def test_short_page(self):
        # Expected absolute scroll positions, including the last six single steps.
        positions = [0, 300, 817, 517, 0, 217, 817, 600, 0, 300, 600, 817, 517, 217, 0]
        centers = [(401, 94 + (-y % 300)) for y in positions]
        guest = Mock()
        with patch.object(web, "pointer"), patch.object(web, "wait_button") as button:
            guest.wait.side_effect = web.PAGING
            button.side_effect = centers
            web.exercise_paging(guest, None, short=True)
            self.assertEqual(button.call_count, len(positions))
            self.assertEqual([c.kwargs["top"] for c in button.call_args_list[1:]],
                             [y - 29 for _, y in centers[1:]])
            guest.wait.side_effect = web.PAGING
            centers[12] = (401, 176)
            button.side_effect = centers
            with self.assertRaisesRegex(RuntimeError, "offset at step 12"):
                web.exercise_paging(guest, None, short=True)

    def test_titles(self):
        progress = b"WEBVIEW_PROGRESS_OK 100\r\n"
        first = progress + b"WEBVIEW_TITLE_OK 1 Page of a program\r\n"
        finished = b"WEBVIEW_FINISHED_OK initial\r\n"
        first += finished
        height = b"WEBVIEW_HEIGHT_OK before 1200 300\r\nWEBVIEW_HEIGHT_OK after 1200 300\r\n"
        grown = b"WEBVIEW_HEIGHT_OK grown 1560 300\r\n"
        second = height + b"WEBVIEW_TITLE_OK 2 Changed\r\n" + grown
        guest = Mock()
        guest.wait.return_value = first
        with patch.object(web, "pointer"), patch.object(web, "wait_button", return_value=(401, 94)):
            guest.log.read_bytes.side_effect = [first, first, first + second]
            web.exercise_titles(guest, None)
            guest.wait.assert_called_once()
            for bad in (first, second + first, first + second * 2, first + second + b"WEBVIEW_FAILED",
                        first.replace(finished, b"") + second, first + second + finished,
                        first[len(progress):] + second, first + progress + second,
                        first.replace(b"100", b"99") + second,
                        first + second.replace(b"1200", b"300", 1),
                        first + second.replace(b"after 1200", b"after 1560"),
                        first + second.replace(grown, b""),
                        first + second.replace(b"1560 300", b"1200 300"),
                        first + second.replace(b"1560 300", b"1560 660")):
                guest.log.read_bytes.side_effect = [b"", first, bad]
                with self.assertRaisesRegex(RuntimeError, "wrong title sequence"):
                    web.exercise_titles(guest, None)
            guest.log.read_bytes.side_effect = [first, first + second]
            with self.assertRaisesRegex(RuntimeError, "before click"):
                web.exercise_titles(guest, None)

    def test_encoded(self):
        lines = [b'WEBVIEW_ENCODED_OK %s ["Pressed",233,8364]\r\n' % step
                 for step in (b"clicked", b"base64", b"utf8", b"mime")]
        answer = b"".join(lines)
        guest = Mock()
        with patch.object(web, "pointer"), patch.object(web, "wait_button", return_value=(401, 94)) as button:
            guest.wait.return_value = answer
            guest.log.read_bytes.return_value = answer
            web.exercise_encoded(guest, None)
            self.assertEqual(button.call_args_list, [call(guest, "encoded-before", web.RED),
                                                     call(guest, "encoded-after", web.GREEN)])
            for reply in (answer.replace(b"233", b"234"), answer + b"WEBVIEW_FAILED", b"AXE_WINDOW_CLOSED"):
                guest.wait.return_value = reply
                with self.assertRaisesRegex(RuntimeError, "wrong decoded"):
                    web.exercise_encoded(guest, None)
            guest.wait.return_value = answer
            for bad in (answer.replace(lines[1], b""), answer + lines[3],
                        lines[0] + lines[2] + lines[1] + lines[3],
                        answer.replace(b"233", b"234", 1), answer + b"WEBVIEW_FAILED"):
                guest.log.read_bytes.return_value = bad
                with self.assertRaisesRegex(RuntimeError, "document sequence"):
                    web.exercise_encoded(guest, None)
            guest.log.read_bytes.return_value = answer
            button.side_effect = [(401, 94), (402, 94)]
            with self.assertRaisesRegex(RuntimeError, "button moved"):
                web.exercise_encoded(guest, None)

    def test_button_with_label(self):
        image = Image.new("RGB", (1024, 768))
        image.paste(web.RED, (302, 65, 502, 125))
        image.paste("white", (365, 85, 440, 105))
        self.assertEqual(web.button(image, web.RED), (401, 94))
        self.assertIsNone(web.button(image, web.GREEN))

    def test_horizontal_button_offset(self):
        for delta in (-1, 0, 1):
            with self.subTest(delta=delta):
                image = Image.new("RGB", (1024, 768))
                x = 302 + delta
                image.paste(web.GREEN, (x, 148, x + 200, 208))
                self.assertEqual(web.button(image, web.GREEN, top=148), (401 + delta, 177))

        # Android can clip the first column at the viewport boundary.
        image = Image.new("RGB", (1024, 768))
        image.paste(web.GREEN, (302, 148, 501, 208))
        self.assertIsNone(web.button(image, web.GREEN, top=148, exact_width=True))
        image.paste(web.GREEN, (501, 148, 502, 208))
        self.assertEqual(web.button(image, web.GREEN, top=148, exact_width=True), (401, 177))

    def test_short_page_button_offset(self):
        for delta in (-1, 0, 1):
            with self.subTest(delta=delta):
                image = Image.new("RGB", (1024, 768))
                y = 148 + delta
                image.paste(web.YELLOW, (302, y, 502, y + 60))
                image.paste("white", (365, y + 20, 440, y + 40))
                center = web.button(image, web.YELLOW, top=148)
                self.assertEqual(center, (401, 177 + delta))
                self.assertEqual(center == (401, 177), delta == 0)

    def test_wrong_size(self):
        image = Image.new("RGB", (1024, 768))
        image.paste(web.GREEN, (302, 65, 502, 135))
        self.assertIsNone(web.button(image, web.GREEN))

    def test_corner_and_clipping(self):
        image = Image.new("RGB", (1024, 768))
        image.paste("blue", (302, 65, 702, 365))
        self.assertTrue(web.initial_size(image))
        self.assertFalse(web.resized(image))
        image.paste("blue", (302, 65, 719, 382))
        self.assertFalse(web.initial_size(image))
        self.assertTrue(web.resized(image))
        image.putpixel((719, 381), (0, 0, 255))
        self.assertFalse(web.resized(image))

    def test_missing_last_pixel(self):
        image = Image.new("RGB", (1024, 768))
        image.paste("blue", (302, 65, 719, 382))
        image.putpixel((718, 381), (0, 0, 0))
        self.assertFalse(web.resized(image))

    def replay(self, log, after, *, lost=False, urls=True, static=b"WEBVIEW_STATIC_OK null",
               unsupported=False):
        guest = Mock()
        answer = b'WEBVIEW_RESIZED ["Pressed","https://example.test/app/",42]'
        marker = b"WEBVIEW_URLS_PRESERVED\n" if urls else b""
        guest.wait.side_effect = [log, marker + (b"WEBVIEW_FAILED" if lost else answer), static]
        with patch.object(web, "pointer") as pointer, patch.object(web, "check_unsupported") as rejection, \
                patch.object(web, "wait_button", side_effect=[(401, 94), after, after, (401, 434), (401, 434)]):
            web.exercise(guest, None, expect_unsupported=unsupported)
            clicks = [
                call((401, 94), "left-down", "left-up", (804, 410)),
                call((500, 580), "left-down", "left-up", (804, 410)),
                call((401, 434), "left-down", "left-up", (804, 410)),
            ]
            if unsupported:
                rejection.assert_called_once_with(guest)
                clicks.insert(2, clicks[1])
            else:
                rejection.assert_not_called()
            self.assertEqual(pointer.return_value.__enter__.return_value.call_args_list, clicks)

    def test_explicit_load_after_rejection(self):
        answer = b'WEBVIEW_RELOADED ["Pressed","https://example.test/app/next/",42]'
        self.replay(web.RESULT, (401, 94), unsupported=True, static=answer)

    def test_reloaded_view_requires_new_url(self):
        stale = web.RESULT.replace(b"WEBVIEW_OK", b"WEBVIEW_RELOADED")
        with self.assertRaisesRegex(RuntimeError, "explicit load"):
            self.replay(web.RESULT, (401, 94), unsupported=True, static=stale)

    def single(self, background, reports=1):
        guest = Mock()
        guest.log.read_bytes.return_value = b"AXE_WEB_UNSUPPORTED LoadStatic\n" * reports
        guest.wait.return_value = web.RESULT
        image = Image.new("RGB", (1024, 768))
        image.paste(background, (302, 65, 702, 365))
        with patch.object(web, "pointer") as pointer, patch.object(web.time, "sleep"), \
                patch.object(web.Image, "open", return_value=image), \
                patch.object(web, "wait_button", return_value=(401, 94)) as button:
            web.exercise_single(guest, None)
            self.assertEqual(button.call_args_list, [
                call(guest, "single-red", web.RED), call(guest, "single-green", web.GREEN)])
            self.assertEqual(pointer.return_value.__enter__.return_value.call_args_list, [
                call((500, 580), "left-down", "left-up", (804, 410)),
                call((401, 94), "left-down", "left-up", (804, 410))])

    def test_single_view(self):
        for color in ("black", "white"):
            self.single(color)

    def test_single_view_rejects_visible_static_page(self):
        with self.assertRaisesRegex(RuntimeError, "not blank"):
            self.single(web.YELLOW)

    def test_single_view_rejects_repeated_request(self):
        with self.assertRaisesRegex(RuntimeError, "one rejection"):
            self.single("white", reports=2)

    def disconnect(self, before, extra=b""):
        guest = Mock()
        guest.log.read_bytes.side_effect = [before, before + extra]
        with patch.object(web, "exercise"), patch.object(web, "reload_lower") as reload_lower:
            web.exercise_disconnect(guest, None)
            reload_lower.assert_called_once_with(guest, None)

    def test_disconnect(self):
        log = b"spawn: '/System/bin/webview'\nAXE_WINDOW_READY\nWeb page disconnected"
        self.disconnect(log)
        with self.assertRaisesRegex(RuntimeError, "one service launch"):
            self.disconnect(log, b"spawn: '/System/bin/webview'")
        with self.assertRaisesRegex(RuntimeError, "one app window"):
            self.disconnect(log, b"AXE_WINDOW_READY")
        with self.assertRaisesRegex(RuntimeError, "Unsupported"):
            self.disconnect(log, b"AXE_WEB_UNSUPPORTED LoadStatic")

    def test_missing_or_late_disconnect(self):
        for log in (b"", b"WEBVIEW_RELOADED\nWeb page disconnected"):
            with self.assertRaisesRegex(RuntimeError, "disconnect before"):
                self.disconnect(log)

    def wheel(self, upper=0, lower=True, returned=(401, 94), lost=False):
        guest = Mock()
        image = Image.new("RGB", (1024, 768))
        image.paste("blue", (302, 65, 719, 382))
        if upper:
            image.paste(web.GREEN, (302, 65, 502, 65 + upper))
        if lower:
            image.paste(web.YELLOW, (302, 405, 502, 465))
        back = image.copy()
        if lost:
            back.paste("black", (302, 405, 502, 465))
        with patch.object(web, "exercise"), patch.object(web, "reload_lower") as reload_lower, \
                patch.object(web.time, "sleep"), \
                patch.object(web, "pointer") as pointer, patch.object(web.Image, "open", side_effect=[image, back]), \
                patch.object(web, "wait_button", return_value=returned):
            web.exercise_wheel(guest, None)
            reload_lower.assert_called_once_with(guest, None)
            self.assertEqual(pointer.return_value.__enter__.return_value.call_args_list, [
                call((600, 250), "wheel-down", "wheel-down", "wheel-down", (804, 410)),
                call((600, 250), "wheel-up", "wheel-up", "wheel-up", (804, 410))])

    def test_wheel(self):
        self.wheel()

    def test_wheel_wrong_view(self):
        with self.assertRaisesRegex(RuntimeError, "upper button"):
            self.wheel(upper=57)
        with self.assertRaisesRegex(RuntimeError, "lower view"):
            self.wheel(lost=True)
        with self.assertRaisesRegex(RuntimeError, "lower view"):
            self.wheel(lower=False)

    def test_wheel_wrong_return_position(self):
        with self.assertRaisesRegex(RuntimeError, "did not return"):
            self.wheel(returned=(401, 99))

    def navigation(self, reply, suffix=b""):
        guest = Mock()
        guest.wait.return_value = reply
        guest.log.read_bytes.return_value = reply + suffix
        with patch.object(web, "pointer") as pointer, patch.object(web.time, "sleep"), \
                patch.object(web, "wait_button", return_value=(401, 94)):
            web.exercise_navigation(guest, None)
            pointer.return_value.__enter__.return_value.assert_called_once_with(
                (401, 94), "left-down", "left-up", (804, 410))

    def test_navigation(self):
        answer = b'WEBVIEW_NAVIGATION_OK https://example.test/app/next ["Next","https://example.test/app/"]'
        preserved = b"WEBVIEW_OVERSIZE_PRESERVED"
        reply = answer + b"\n" + preserved
        self.navigation(reply)
        with self.assertRaisesRegex(RuntimeError, "oversized load changed"):
            self.navigation(answer)
        for data in (preserved + answer, reply + preserved):
            with self.assertRaisesRegex(RuntimeError, "unexpected oversized"):
                self.navigation(data)
        for data in (reply.replace(b"/next", b"/other"), reply.replace(b'/app/"', b'/app/next"')):
            with self.assertRaisesRegex(RuntimeError, "target or document"):
                self.navigation(data)
        for suffix in (reply, b"WEBVIEW_FAILED"):
            with self.assertRaisesRegex(RuntimeError, "unexpected link callbacks"):
                self.navigation(reply, suffix)

    def test_static_button_is_in_second_view(self):
        image = Image.new("RGB", (1024, 768))
        image.paste(web.YELLOW, (302, 65, 502, 125))
        self.assertIsNone(web.button(image, web.YELLOW, 405))
        image.paste(web.YELLOW, (302, 405, 502, 465))
        self.assertEqual(web.button(image, web.YELLOW, 405), (401, 434))
        image.paste(web.RED, (302, 405, 502, 465))
        self.assertIsNone(web.button(image, web.YELLOW, 405))

    def rejection(self, reports=1, color=None, background="black"):
        guest = Mock()
        guest.log.read_bytes.return_value = b"AXE_WEB_UNSUPPORTED LoadStatic\n" * reports
        image = Image.new("RGB", (1024, 768))
        image.paste("blue", (302, 65, 719, 382))
        image.paste(web.GREEN, (302, 65, 502, 125))
        image.paste(background, (302, 405, 702, 525))
        if color:
            image.paste(color, (302, 405, 502, 465))
        with patch.object(web.Image, "open", return_value=image):
            web.check_unsupported(guest)

    def test_blank_on_rejection(self):
        self.rejection()

    def test_white_frame_on_rejection(self):
        self.rejection(background="white")

    def test_visible_page_on_rejection(self):
        for color in (web.RED, web.YELLOW):
            with self.assertRaisesRegex(RuntimeError, "not blank"):
                self.rejection(color=color)

    def test_missing_or_repeated_rejection(self):
        for count in (0, 2):
            with self.assertRaisesRegex(RuntimeError, "one rejection"):
                self.rejection(reports=count)

    def test_script_result_in_static_view(self):
        with self.assertRaisesRegex(RuntimeError, "Static WebView"):
            self.replay(web.RESULT, (401, 94), static=b"WEBVIEW_FAILED 42")

    def test_missing_url_check(self):
        with self.assertRaisesRegex(RuntimeError, "replaced a WebView URL"):
            self.replay(web.RESULT, (401, 94), urls=False)

    def test_lost_document(self):
        with self.assertRaisesRegex(RuntimeError, "lost the document"):
            self.replay(web.RESULT, (401, 94), lost=True)

    def test_matching_answer_and_position(self):
        self.replay(web.RESULT, (401, 94))

    def test_wrong_base_url(self):
        with self.assertRaisesRegex(RuntimeError, "base URL"):
            self.replay(web.RESULT.replace(b"/app/", b"/"), (401, 94))

    def test_moved_button(self):
        with self.assertRaisesRegex(RuntimeError, "moved"):
            self.replay(web.RESULT, (402, 94))


if __name__ == "__main__":
    unittest.main()
