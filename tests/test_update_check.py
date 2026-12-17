import io
import json
import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))
import update_check  # noqa: E402


def check(body, current="1.2.0"):
    with mock.patch("urllib.request.urlopen", return_value=io.BytesIO(body.encode())):
        return update_check.check_for_update(current)


class CheckForUpdate(unittest.TestCase):
    def test_newer(self):
        self.assertEqual(check(json.dumps({"tag_name": "v1.3.0"})), "1.3.0")
        self.assertEqual(check(json.dumps({"tag_name": "1.10.0"})), "1.10.0")

    def test_not_newer_or_unreadable(self):
        for body in ('{"tag_name": "v1.2.0"}', '{"tag_name": "v1.1.0"}', '{"tag_name": "beta"}',
                     '{"tag_name": null}', "{}", "[]", "<html>"):
            self.assertIsNone(check(body), body)

    def test_network_error(self):
        with mock.patch("urllib.request.urlopen", side_effect=OSError):
            self.assertIsNone(update_check.check_for_update("1.2.0"))


if __name__ == "__main__":
    unittest.main()
