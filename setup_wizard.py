"""
EasyCover 互動式模型下載精靈（Windows / macOS 共用）：
- 讓使用者一鍵選擇要預先下載的主唱轉譜模型體量（Small / Medium / Large / 全部 / 跳過）
- 可選一併預先下載人聲分離、去混響與拍點模型（約 1.8 GB），避免首次處理歌曲時等待下載
"""
import argparse
import os
import shutil
import sys
import tempfile
import urllib.request

from config import (
    BEAT_THIS_CHECKPOINT,
    DEREVERB_MODEL_NAME,
    KARAOKE_MODEL_NAME,
    MODEL_DIR,
    ROFORMER_VOCAL_MODEL,
)
from game_engine import (
    GAME_MODEL_VARIANTS,
    ensure_game_model,
    is_game_model_installed,
)

CORE_SEP_MODELS = (
    ("第一階段：人聲／伴奏分離 (BS-RoFormer)", ROFORMER_VOCAL_MODEL),
    ("第二階段：主唱／和聲分離 (Mel-RoFormer Karaoke)", KARAOKE_MODEL_NAME),
    ("人聲去混響 (UVR-DeEcho-DeReverb)", DEREVERB_MODEL_NAME),
)


def _is_core_model_installed(filename):
    return os.path.isfile(os.path.join(MODEL_DIR, filename))


def _is_beat_this_installed():
    return os.path.isfile(BEAT_THIS_CHECKPOINT)


def _download_beat_this_checkpoint():
    if _is_beat_this_installed():
        print(f"[已就緒] 拍點模型：{os.path.basename(BEAT_THIS_CHECKPOINT)}")
        return

    from beat_this.inference import CHECKPOINT_URL

    url = f"{CHECKPOINT_URL}/final0.ckpt"
    os.makedirs(MODEL_DIR, exist_ok=True)
    tmp_dir = tempfile.mkdtemp(prefix="beat_this_dl_", dir=MODEL_DIR)
    tmp_file = os.path.join(tmp_dir, "beat_this-final0.ckpt")
    try:
        print("[下載中] 拍點與小節偵測模型 (beat_this-final0.ckpt)...")
        req = urllib.request.Request(url, headers={"User-Agent": "EasyCover"})
        with urllib.request.urlopen(req, timeout=60) as resp, open(tmp_file, "wb") as out:
            total = int(resp.headers.get("Content-Length") or 0)
            downloaded = 0
            last_pct = -1
            while True:
                chunk = resp.read(1 << 20)
                if not chunk:
                    break
                out.write(chunk)
                downloaded += len(chunk)
                if total > 0:
                    pct = int(downloaded * 100 / total)
                    if pct >= last_pct + 10 or pct == 100:
                        last_pct = pct
                        print(f"\r  下載進度：{pct:3d}% ({downloaded / 1048576:.1f} / {total / 1048576:.1f} MB)", end="", flush=True)
            if total > 0:
                print()
        shutil.move(tmp_file, BEAT_THIS_CHECKPOINT)
        print(f"[完成] 拍點模型已儲存至：{BEAT_THIS_CHECKPOINT}")
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)


def download_core_models():
    """預先下載 BS-RoFormer、Mel-RoFormer Karaoke、DeReverb 與 beat_this 模型。"""
    os.makedirs(MODEL_DIR, exist_ok=True)
    missing_sep = [(label, fname) for label, fname in CORE_SEP_MODELS if not _is_core_model_installed(fname)]
    if missing_sep:
        from audio_separator.separator import Separator

        sep = Separator(model_file_dir=MODEL_DIR)
        for label, fname in missing_sep:
            print(f"\n[下載中] {label} ({fname})...")
            sep.download_model_files(fname)
            print(f"[完成] {label}")
    else:
        print("[已就緒] 三個分離／去混響模型皆已存在。")

    _download_beat_this_checkpoint()


def print_status():
    print("\n--- 目前模型安裝狀態 ---")
    for key in ("small", "medium", "large"):
        info = GAME_MODEL_VARIANTS[key]
        tag = "已安裝" if is_game_model_installed(MODEL_DIR, key) else "未下載"
        print(f"  - 主唱轉譜 {info['label']:<28} [{tag}]")

    core_count = sum(1 for _, f in CORE_SEP_MODELS if _is_core_model_installed(f)) + (1 if _is_beat_this_installed() else 0)
    print(f"  - 核心分離／去混響／拍點模型（4 個，共約 1.8 GB） [{core_count}/4 已安裝]")


def _prompt_game_sizes():
    print("\n[步驟 1/2] 選擇要預先下載的主唱轉譜模型（GAME ONNX）：")
    print("  [1] Small  （約  44 MB，輕量快速，推薦）")
    print("  [2] Medium （約 171 MB，均衡推薦）")
    print("  [3] Large  （約 345 MB，最高精度）")
    print("  [4] 全部三個都下載")
    print("  [0] 先跳過（之後在介面切換時自動下載）")
    choice = input("請輸入選項 [預設 1]：").strip() or "1"
    mapping = {
        "1": ["small"],
        "2": ["medium"],
        "3": ["large"],
        "4": ["small", "medium", "large"],
        "0": [],
    }
    return mapping.get(choice, ["small"])


def _prompt_core_models():
    core_missing = (
        sum(1 for _, f in CORE_SEP_MODELS if not _is_core_model_installed(f))
        + (0 if _is_beat_this_installed() else 1)
    )
    if core_missing == 0:
        print("\n[步驟 2/2] 核心分離／去混響／拍點模型已全數就緒，略過下載。")
        return False

    print(f"\n[步驟 2/2] 尚有 {core_missing} 個核心分離／去混響／拍點模型未下載（全套約 1.8 GB）。")
    print("  現在預先下載後，開啟 EasyCover 即可直接離線使用；若跳過，首次處理歌曲時也會自動下載。")
    ans = input("是否現在一併下載？[Y/n，預設 Y]：").strip().lower()
    return ans in ("", "y", "yes")


def run_wizard(game_sizes=None, include_core=None, check_only=False):
    os.makedirs(MODEL_DIR, exist_ok=True)
    print("==============================================")
    print("  EasyCover 模型下載精靈")
    print("==============================================")
    print_status()
    if check_only:
        return 0

    selected_games = _prompt_game_sizes() if game_sizes is None else list(game_sizes)
    do_core = _prompt_core_models() if include_core is None else bool(include_core)

    errors = []
    for size in selected_games:
        try:
            ensure_game_model(MODEL_DIR, size)
        except Exception as exc:
            print(f"[錯誤] 下載 GAME ({size}) 失敗：{exc}")
            errors.append(str(exc))

    if do_core:
        try:
            download_core_models()
        except Exception as exc:
            print(f"[錯誤] 下載核心模型失敗：{exc}")
            errors.append(str(exc))

    print_status()
    if errors:
        print("\n[警告] 部分模型下載失敗，請確認網路連線後重新執行安裝精靈，或於首次處理歌曲時自動重試。")
        return 1
    print("\n所有選定模型已準備就緒！")
    return 0


def main():
    parser = argparse.ArgumentParser(description="EasyCover 模型下載精靈")
    parser.add_argument("--check", action="store_true", help="只顯示目前模型安裝狀態，不進行下載")
    parser.add_argument("--game", choices=["small", "medium", "large", "all", "none"], default=None, help="直接指定 GAME 模型體量")
    parser.add_argument("--core", action="store_true", help="直接下載核心分離與拍點模型")
    parser.add_argument("--skip-core", action="store_true", help="略過核心分離與拍點模型")
    args = parser.parse_args()

    game_sizes = None
    if args.game == "all":
        game_sizes = ["small", "medium", "large"]
    elif args.game == "none":
        game_sizes = []
    elif args.game:
        game_sizes = [args.game]

    include_core = True if args.core else (False if args.skip_core else None)
    sys.exit(run_wizard(game_sizes=game_sizes, include_core=include_core, check_only=args.check))


if __name__ == "__main__":
    main()
