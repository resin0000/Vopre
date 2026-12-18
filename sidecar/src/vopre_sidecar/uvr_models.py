"""電腦上裝過 Ultimate Vocal Remover (UVR) 時，沿用它已下載的相同模型，省下重複下載。

只讀取 UVR 的資料夾；內容（SHA-256）完全相同才複製一份到自己的 models 資料夾。
"""
import hashlib
import os
import shutil
import sys

_SHA256 = {
    "Kim_Vocal_2.onnx": "ce74ef3b6a6024ce44211a07be9cf8bc6d87728cc852a68ab34eb8e58cde9c8b",
    "UVR_MDXNET_KARA_2.onnx": "bf32e15105a09c0f7dddd2b67346146334d6f3ecb399ed7638eba2ab07cbf5f4",
    "UVR-DeEcho-DeReverb.pth": "e644028ec82865dc0fe082bc6fea85a43f7c71cfe375caee2da2d154aa661ee7",
    "model_bs_roformer_ep_317_sdr_12.9755.ckpt": "5b84f37e8d444c8cb30c79d77f613a41c05868ff9c9ac6c7049c00aefae115aa",
    "bs_roformer_karaoke_anvuew.ckpt": "206d04757cb5f75ca3b55f8a0a48f5c26aa2351d4ff3c7adbfc9affa30ea3ae4",
}


def _model_dirs():
    """可能的 UVR models 資料夾：預設安裝位置，加上登錄檔記錄的自訂位置。"""
    homes = [os.path.join(os.environ.get("LOCALAPPDATA", ""), "Programs", "Ultimate Vocal Remover")]
    if sys.platform == "win32":
        import winreg

        path = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
        for root in (winreg.HKEY_CURRENT_USER, winreg.HKEY_LOCAL_MACHINE):
            try:
                with winreg.OpenKey(root, path) as parent:
                    for index in range(winreg.QueryInfoKey(parent)[0]):
                        try:
                            with winreg.OpenKey(parent, winreg.EnumKey(parent, index)) as key:
                                if winreg.QueryValueEx(key, "DisplayName")[0].startswith("Ultimate Vocal Remover"):
                                    homes.append(winreg.QueryValueEx(key, "InstallLocation")[0])
                        except OSError:
                            continue
            except OSError:
                continue
    return [os.path.join(home, "models") for home in homes if os.path.isdir(os.path.join(home, "models"))]


def _sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def copy_from_uvr(name, model_dir):
    """UVR 有一模一樣的模型就複製過來並回傳 True；其他情況回傳 False（照常下載）。"""
    target = os.path.join(model_dir, name)
    if name not in _SHA256 or os.path.isfile(target):
        return False
    partial = f"{target}.{os.getpid()}.partial"
    try:
        for base in _model_dirs():
            for folder, _, files in os.walk(base):
                source = os.path.join(folder, name)
                if name in files and _sha256(source) == _SHA256[name]:
                    shutil.copyfile(source, partial)
                    os.replace(partial, target)
                    return True
    except OSError:
        pass  # 讀不到或空間不足：交給下載流程處理與回報
    finally:
        if os.path.exists(partial):
            os.remove(partial)
    return False
