"""
Vopre 互動式模型下載精靈（Windows / macOS 共用）：
- 讓使用者一鍵選擇安裝「效能版（輕量快速，約 450 MB）」或「品質版（頂規精度，約 1.4 GB）」，
  或自訂分別挑選分離方案（MDX / RoFormer）、GAME 主唱模型體量（Small / Medium / Large）與去混響／拍點模型。
"""
import argparse
import os
import shutil
import sys
import tempfile
import urllib.request

from config import (
    BEAT_THIS_CHECKPOINT,
    MODEL_DIR,
    SEP_MODES,
    is_sep_mode_installed,
    resolve_dereverb_model,
)
from game_engine import (
    GAME_MODEL_VARIANTS,
    ensure_game_model,
    is_game_model_installed,
)
from uvr_models import copy_from_uvr


def _is_model_file_installed(filename):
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
        print("\n[下載中] 拍點與小節偵測模型 (beat_this-final0.ckpt)...")
        req = urllib.request.Request(url, headers={"User-Agent": "Vopre"})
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


def download_separator_models(sep_modes, include_dereverb=True):
    """依選擇的分離方案（fast / balanced / quality）與去混響設定下載缺少的模型檔。"""
    os.makedirs(MODEL_DIR, exist_ok=True)
    targets = []
    for mode in sep_modes:
        info = SEP_MODES[mode]
        targets.append((f"{info['label']} - 第一階段", info["stage1"]))
        targets.append((f"{info['label']} - 第二階段", info["stage2"]))
    if include_dereverb:
        dereverb_name = resolve_dereverb_model(MODEL_DIR)
        targets.append((f"人聲去混響 ({dereverb_name})", dereverb_name))

    missing = [(label, fname) for label, fname in targets if not _is_model_file_installed(fname)]
    if not missing:
        print("[已就緒] 選定的分離與去混響模型皆已存在。")
        return

    from audio_separator.separator import Separator

    sep = Separator(model_file_dir=MODEL_DIR)
    for label, fname in missing:
        print(f"\n[下載中] {label} ({fname})...")
        if copy_from_uvr(fname, MODEL_DIR):
            print(f"[沿用] 使用 Ultimate Vocal Remover 已下載的 {fname}")
        sep.download_model_files(fname)
        print(f"[完成] {label}")


def print_status():
    print("\n--- 目前模型安裝狀態 ---")
    for mode in ("fast", "balanced", "quality"):
        info = SEP_MODES[mode]
        tag = "已安裝" if is_sep_mode_installed(mode, MODEL_DIR) else "未下載"
        print(f"  - 分離方案 {info['label']:<38} [{tag}]")
    for key in ("small", "medium", "large"):
        info = GAME_MODEL_VARIANTS[key]
        tag = "已安裝" if is_game_model_installed(MODEL_DIR, key) else "未下載"
        print(f"  - 主唱轉譜 {info['label']:<38} [{tag}]")
    dereverb_name = resolve_dereverb_model(MODEL_DIR)
    aux_count = (1 if _is_model_file_installed(dereverb_name) else 0) + (1 if _is_beat_this_installed() else 0)
    print(f"  - 共用輔助（{dereverb_name} + 拍點模型）       [{aux_count}/2 已安裝]")


def _prompt_interactive():
    print("\n請選擇要預先下載的模型方案：")
    print("  [1] 輕量快速版 (fast)     ：Kim2 MDX + GAME Small + 去混響 + 拍點（全套約 300~450 MB）")
    print("  [2] 平衡推薦版 (balanced) ：Voc_FT ONNX + GAME Medium + 去混響 + 拍點（全套約 430 MB，全顯卡 ONNX 加速）")
    print("  [3] 最高精度版 (quality)  ：BS-RoFormer + GAME Large + 去混響 + 拍點（約 1.4 GB，僅建議 NVIDIA 顯卡）")
    print("  [4] 自訂挑選（分別選分離方案與 GAME 大／中／小）")
    print("  [0] 先跳過（之後在介面第一次處理歌曲時自動下載）")
    choice = input("請輸入選項 [預設 2]：").strip() or "2"

    if choice == "1":
        return ["fast"], ["small"], True
    if choice == "2":
        return ["balanced"], ["medium"], True
    if choice == "3":
        return ["quality"], ["large"], True
    if choice == "0":
        return [], [], False

    # 自訂模式
    print("\n  [自訂 1/3] 選擇分軌分離模型：")
    print("    [1] 輕量版 Kim2 MDX（約 120 MB）")
    print("    [2] 平衡版 Voc_FT ONNX（約 120 MB，主唱更乾淨且全顯卡加速）")
    print("    [3] 最高精度版 BS-RoFormer（約 0.8 GB，僅 CUDA 顯卡加速）")
    print("    [4] 全部下載")
    print("    [0] 跳過")
    s_ans = input("  請輸入選項 [預設 2]：").strip() or "2"
    sep_map = {"1": ["fast"], "2": ["balanced"], "3": ["quality"], "4": ["fast", "balanced", "quality"], "0": []}
    sep_modes = sep_map.get(s_ans, ["balanced"])

    print("\n  [自訂 2/3] 選擇主唱轉譜模型（GAME ONNX）：")
    print("    [1] Small  （約  44 MB，輕量快速）")
    print("    [2] Medium （約 171 MB，均衡推薦）")
    print("    [3] Large  （約 345 MB，最高精度）")
    print("    [4] 全部三個都下載")
    print("    [0] 跳過")
    g_ans = input("  請輸入選項 [預設 1]：").strip() or "1"
    game_map = {"1": ["small"], "2": ["medium"], "3": ["large"], "4": ["small", "medium", "large"], "0": []}
    game_sizes = game_map.get(g_ans, ["small"])

    aux_ans = input("\n  [自訂 3/3] 一併預載去混響與拍點模型（約 290 MB）？[Y/n，預設 Y]：").strip().lower()
    include_aux = aux_ans in ("", "y", "yes")
    return sep_modes, game_sizes, include_aux


def run_wizard(sep_modes=None, game_sizes=None, include_aux=None, check_only=False):
    os.makedirs(MODEL_DIR, exist_ok=True)
    print("==============================================")
    print("  Vopre 模型下載精靈")
    print("==============================================")
    print_status()
    if check_only:
        return 0

    if sep_modes is None and game_sizes is None and include_aux is None:
        sep_modes, game_sizes, include_aux = _prompt_interactive()
    else:
        sep_modes = list(sep_modes or [])
        game_sizes = list(game_sizes or [])
        include_aux = bool(include_aux)

    errors = []
    if sep_modes or include_aux:
        try:
            download_separator_models(sep_modes, include_dereverb=include_aux)
        except Exception as exc:
            print(f"[錯誤] 下載分離／去混響模型失敗：{exc}")
            errors.append(str(exc))

    if include_aux:
        try:
            _download_beat_this_checkpoint()
        except Exception as exc:
            print(f"[錯誤] 下載拍點模型失敗：{exc}")
            errors.append(str(exc))

    for size in game_sizes:
        try:
            ensure_game_model(MODEL_DIR, size)
        except Exception as exc:
            print(f"[錯誤] 下載 GAME ({size}) 失敗：{exc}")
            errors.append(str(exc))

    print_status()
    if errors:
        print("\n[警告] 部分模型下載失敗，請確認網路連線後重新執行安裝精靈，或於首次處理歌曲時自動重試。")
        return 1
    print("\n所有選定模型已準備就緒！")
    return 0


def main():
    parser = argparse.ArgumentParser(description="Vopre 模型下載精靈")
    parser.add_argument("--check", action="store_true", help="只顯示目前模型安裝狀態，不進行下載")
    parser.add_argument("--preset", choices=["fast", "balanced", "quality"], default=None, help="直接套用輕量版 (fast)、平衡版 (balanced) 或最高精度版 (quality)")
    parser.add_argument("--sep", choices=["fast", "balanced", "quality", "both", "all", "none"], default=None, help="指定分離方案")
    parser.add_argument("--game", choices=["small", "medium", "large", "all", "none"], default=None, help="指定 GAME 模型體量")
    parser.add_argument("--skip-aux", action="store_true", help="略過去混響與拍點模型")
    args = parser.parse_args()

    if args.preset == "fast":
        sys.exit(run_wizard(["fast"], ["small"], not args.skip_aux, check_only=args.check))
    if args.preset == "balanced":
        sys.exit(run_wizard(["balanced"], ["small"], not args.skip_aux, check_only=args.check))
    if args.preset == "quality":
        sys.exit(run_wizard(["quality"], ["large"], not args.skip_aux, check_only=args.check))

    if args.sep is None and args.game is None and not args.skip_aux:
        sys.exit(run_wizard(check_only=args.check))

    sep_map = {
        "fast": ["fast"], "balanced": ["balanced"], "quality": ["quality"],
        "both": ["fast", "quality"], "all": ["fast", "balanced", "quality"],
        "none": [], None: [],
    }
    game_map = {"small": ["small"], "medium": ["medium"], "large": ["large"], "all": ["small", "medium", "large"], "none": [], None: []}
    sys.exit(run_wizard(sep_map[args.sep], game_map[args.game], not args.skip_aux, check_only=args.check))


if __name__ == "__main__":
    main()
