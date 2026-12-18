import hashlib
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))
import uvr_models  # noqa: E402


class CopyFromUvrTest(unittest.TestCase):
    def run_case(self, content):
        with tempfile.TemporaryDirectory() as uvr, tempfile.TemporaryDirectory() as ours:
            os.makedirs(os.path.join(uvr, "MDX_Net_Models"))
            with open(os.path.join(uvr, "MDX_Net_Models", "m.onnx"), "wb") as f:
                f.write(content)
            with mock.patch.object(uvr_models, "_model_dirs", return_value=[uvr]), \
                    mock.patch.dict(uvr_models._SHA256, {"m.onnx": hashlib.sha256(b"good").hexdigest()}):
                copied = uvr_models.copy_from_uvr("m.onnx", ours)
            return copied, os.listdir(ours)

    def test_same_content_is_copied(self):
        self.assertEqual(self.run_case(b"good"), (True, ["m.onnx"]))

    def test_different_content_is_left_to_download(self):
        self.assertEqual(self.run_case(b"other"), (False, []))


if __name__ == "__main__":
    unittest.main()
