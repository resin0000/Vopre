"""
檔案被占用時稍等再試。Windows 會鎖住開著的檔案：App 的播放器收到通知後要一點時間才會放開，
防毒軟體也常短暫占用剛寫好的檔案。
"""

import os
import time

from .user_errors import UserError

LOCK_WAIT_SEC = 2.0
_RETRY_EVERY_SEC = 0.05


def retry_locked(action, *args, wait=None, **kwargs):
    """執行 action；遇到 PermissionError 就再試，超過 wait 秒（預設 LOCK_WAIT_SEC）才把錯誤丟出去。"""
    deadline = time.monotonic() + (LOCK_WAIT_SEC if wait is None else wait)
    while True:
        try:
            return action(*args, **kwargs)
        except PermissionError:
            if time.monotonic() >= deadline:
                raise
        time.sleep(_RETRY_EVERY_SEC)


def wait_unlocked(*paths):
    """
    覆寫這些檔案之前呼叫：等到每個都能寫入（不存在的不算）。還是被占用就丟出看得懂的錯誤。
    要一起換掉的檔案一次傳進來，才不會寫了一半才發現另一個寫不進去。
    """
    for path in paths:
        try:
            retry_locked(_open_for_writing, path)
        except PermissionError as exc:
            raise UserError("error.file_in_use", path=path) from exc


def _open_for_writing(path):
    if os.path.isfile(path):
        with open(path, "r+b"):
            pass
