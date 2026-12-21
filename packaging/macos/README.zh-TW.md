# 在 Mac 上打包 Vopre

這份說明給「在別人的 Mac 上幫忙打包」用：從一台什麼都沒裝的 Mac，到做出 `Vopre.app` 和 `.dmg`。

- 支援：Apple Silicon（M1 以後）。Intel Mac 也能編譯，但沒有 GPU 加速，只能用 CPU 慢慢跑。
- macOS 需要 **12.3 以上**（Apple GPU 加速的最低版本）。
- 硬碟空間：編譯約需 **10 GB**；第一次啟動 App 後，Python 環境與模型另外需要數 GB。
- 時間：第一次編譯約 15–30 分鐘，之後重新編譯只要幾分鐘。

## 1. 安裝工具（只要做一次）

打開「終端機」（Terminal），依序執行：

```bash
# Xcode Command Line Tools（會跳出視窗，按「安裝」；不需要裝完整的 Xcode）
xcode-select --install

# Rust（照畫面按 Enter 選預設即可），裝完「關掉終端機再重新打開」
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

確認都裝好了：

```bash
xcode-select -p      # 會印出一個路徑
cargo --version      # 會印出版本號
```

## 2. 取得原始碼

專案是私人 repo，擇一：

- **用 git**（需要能存取 repo 的 GitHub 帳號）：
  ```bash
  git clone -b dev/rust https://github.com/resin0000/Vopre.git
  cd Vopre
  ```
  要求輸入密碼時，請貼上 GitHub 的 Personal Access Token（不是登入密碼）。
- **用壓縮檔**：在 GitHub 網頁登入後，切到 `dev/rust` 分支 → Code → Download ZIP，解壓縮後在終端機 `cd` 進資料夾。

## 3. 打包

```bash
./packaging/macos/build-app.sh
```

如果出現 `Permission denied`，先執行 `chmod +x packaging/macos/build-app.sh` 再試一次。

完成後會在 `dist/` 看到：

| 檔案 | 用途 |
|---|---|
| `Vopre.app` | App 本體 |
| `Vopre-<版本>-arm64.dmg` | 安裝用磁碟映像，打開後把 Vopre 拖進「應用程式」 |
| `Vopre-<版本>-arm64.zip` | 同一個 App 的壓縮檔 |
| `vopre-cli` | 指令列工具，用來在沒有介面的情況下測試引擎 |

其他選項：

- `--no-dmg`：只做 `Vopre.app`，不做 `.dmg` / `.zip`（比較快）
- `--universal`：同時支援 Apple Silicon 與 Intel（編譯時間加倍、檔案變大）

## 4. 測試

```bash
open dist/Vopre.app
```

第一次啟動會選資料夾、下載 uv、FFmpeg、Python 環境與模型，需要一段時間與網路。

**要看詳細訊息時**，改用終端機直接執行，錯誤會印在畫面上：

```bash
dist/Vopre.app/Contents/MacOS/vopre
```

**只測引擎（不開介面）：**

```bash
dist/vopre-cli setup     # 下載 uv / FFmpeg / Python 環境
dist/vopre-cli info      # 應該看到 "Mps (Apple M…)"，代表有用到 Apple GPU
dist/vopre-cli run --url "https://youtu.be/..." --sep fast
```

`info` 若顯示 `CpuBuild` 而不是 `Mps`，代表沒抓到 Apple GPU（Intel Mac 或 macOS 太舊）。

## 5. 回報問題時請附上

1. 終端機裡的錯誤訊息（編譯失敗時，從第一個 `error` 開始往下複製）
2. `sw_vers` 與 `uname -m` 的輸出（macOS 版本與晶片）
3. 執行中的問題：資料夾裡的 `logs/sidecar.log`（預設資料夾是 `~/.vopre`，或第一次啟動時選的位置）
4. 處理一首歌花的時間，以及「運算裝置」顯示的內容

## 6. 給其他人用

用這個腳本做的 App 只有「臨時簽章」（ad-hoc），在打包的那台 Mac 上可以直接開；
複製到別台 Mac 時，第一次開啟會被 macOS 擋下：

1. 在 Finder 對 Vopre 按右鍵 → 打開；或
2. 到「系統設定 → 隱私權與安全性」，往下找到 Vopre 的提示，按「強制打開」。

要讓別人雙擊就能開，需要 Apple Developer 帳號（每年 US$99）做正式簽章與公證，之後再處理。
