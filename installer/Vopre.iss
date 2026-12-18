; Vopre 安裝精靈。用 installer\build.ps1 建置。
#ifndef AppVersion
  #error 請用 installer\build.ps1 建置（版本號讀自 src\version.py）
#endif
; 裝完大約占用的空間（GB，顯示用）與安裝時需要的可用空間（含下載暫存）
#define GpuSize "8"
#define DmlSize "3.5"
#define CpuSize "3"
#define GpuFree "14"
#define DmlFree "6"
#define CpuFree "5"

; /DTestBuild：開發時驗證安裝流程用，不會動到正式版的登記與捷徑
#ifdef TestBuild
  #define IconName "Vopre Test"
#else
  #define IconName "Vopre"
#endif

[Setup]
#ifdef TestBuild
AppId=VopreTest
#else
AppId={{8E0B7C52-3B0E-4E55-9E0B-6B6A1D7E4C11}
#endif
AppName=Vopre
AppVersion={#AppVersion}
AppPublisher=resin0000
; 裝在使用者自己的資料夾：不需要系統管理員，程式也能在旁邊寫入模型與成品
DefaultDirName={localappdata}\Programs\Vopre
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=build
OutputBaseFilename=Vopre_Setup
SetupIconFile=..\assets\favicon.ico
UninstallDisplayIcon={app}\Vopre.exe
WizardStyle=modern
; 每次都先讓使用者選語言
ShowLanguageDialog=yes
UsePreviousLanguage=yes
Compression=lzma2
SolidCompression=yes
; 實際占用主要是安裝時下載的套件與模型
ExtraDiskSpaceRequired=4294967296

[Languages]
Name: "zhtw"; MessagesFile: "ChineseTraditional.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"

[CustomMessages]
zhtw.PrepareTitle=正在準備 Vopre
zhtw.PrepareText=需要下載數 GB 的套件與模型，請保持網路連線。
zhtw.StepText=步驟 %1 / %2：%3
zhtw.FailText=安裝沒有完成。請確認網路連線與硬碟空間後按「重試」，已下載的部分會保留。
zhtw.DetailText=詳細訊息：%1
zhtw.DeviceTitle=選擇版本
zhtw.DeviceSub=AI 模型是在你自己的電腦上執行的：歌曲不用上傳，依選擇需要下載數 GB 套件與模型。
zhtw.DeviceHelp=之後想切換版本，隨時重新執行這個安裝檔即可。
zhtw.DeviceGpu=[最高精度 A] 完整 NVIDIA 顯卡版：約 {#GpuSize} GB｜音質最好（支援 RoFormer），但體積最大、速度較慢且僅限 N 卡；RTX 50 系列尚未實測。
zhtw.DeviceDml=[平衡全顯卡 C] 輕量 DirectML 版：約 {#DmlSize} GB｜免裝龐大 CUDA！NVIDIA／AMD／Intel 顯卡皆可加速，適用「平衡 ONNX / 輕量」方案。
zhtw.DeviceCpu=[輕量相容 B] 純 CPU 版：約 {#CpuSize} GB｜不需顯卡、任何電腦都能跑，建議搭配「輕量」方案（3 分鐘的歌約 6 分鐘以上）。
zhtw.NoNvidia=（這台電腦沒有偵測到 NVIDIA 顯示卡）
zhtw.CancelAsk=要取消安裝嗎？已下載的部分會保留，重新執行安裝檔可以接著裝。
zhtw.Cancelled=已取消。重新執行安裝檔可以接著裝。
zhtw.PickDevice=請先選擇一個版本。
zhtw.LowSpace=硬碟空間不足：安裝這個版本需要約 %1 GB 可用空間，目前剩 %2 GB。
en.PrepareTitle=Preparing Vopre
en.PrepareText=Packages and models (several GB) will be downloaded. Please stay online.
en.StepText=Step %1 of %2: %3
en.FailText=Setup did not finish. Check your internet connection and disk space, then press Retry. Downloaded parts are kept.
en.DetailText=Details: %1
en.DeviceTitle=Choose a version
en.DeviceSub=The AI models run on your own computer: songs are never uploaded, and packages/models must be downloaded once.
en.DeviceHelp=To switch later, run this setup again.
en.DeviceGpu=[Highest quality A] Full NVIDIA GPU: ~{#GpuSize} GB | Best vocals & harmony (BS-RoFormer), largest download, slower, NVIDIA only (RTX 50 untested).
en.DeviceDml=[Balanced GPU C] Lightweight DirectML: ~{#DmlSize} GB | No huge CUDA runtime! GPU-accelerated on NVIDIA, AMD & Intel for Balanced ONNX / Fast models.
en.DeviceCpu=[Light CPU B] CPU-only: ~{#CpuSize} GB | Works on any PC without a GPU (best with Fast models; a 3-min song takes 6+ min).
en.NoNvidia=(no NVIDIA graphics card found on this PC)
en.CancelAsk=Cancel setup? Downloaded parts are kept; run the setup again to continue.
en.Cancelled=Cancelled. Run the setup again to continue.
en.PickDevice=Please choose a version first.
en.LowSpace=Not enough disk space: this version needs about %1 GB free, but only %2 GB is available.
ja.PrepareTitle=Vopre を準備しています
ja.PrepareText=パッケージとモデル（数 GB）をダウンロードします。ネット接続を保ってください。
ja.StepText=ステップ %1 / %2：%3
ja.FailText=セットアップが完了しませんでした。ネット接続と空き容量を確認して「再試行」を押してください。ダウンロード済みの分は残ります。
ja.DetailText=詳細：%1
ja.DeviceTitle=バージョンを選択
ja.DeviceSub=AI モデルはお使いの PC で動作します。曲はアップロードされませんが、初回のみダウンロードが必要です。
ja.DeviceHelp=後で変更するには、このセットアップをもう一度実行してください。
ja.DeviceGpu=[最高精度 A] フル NVIDIA GPU 版：約 {#GpuSize} GB｜最も高音質（RoFormer 対応）ですが大容量・低速・NVIDIA 専用です（RTX 50 は未検証）。
ja.DeviceDml=[バランス GPU C] 軽量 DirectML 版：約 {#DmlSize} GB｜巨大な CUDA 不要！NVIDIA / AMD / Intel GPU でバランス ONNX・軽量版を高速処理。
ja.DeviceCpu=[軽量互換 B] CPU 版：約 {#CpuSize} GB｜GPU 不要でどの PC でも動作（軽量モデル推奨・3 分の曲で 6 分以上）。
ja.NoNvidia=（この PC では NVIDIA グラフィックカードが見つかりません）
ja.CancelAsk=セットアップを中止しますか？ダウンロード済みの分は残り、もう一度実行すると続きから進みます。
ja.Cancelled=中止しました。もう一度実行すると続きから進みます。
ja.PickDevice=先にバージョンを選んでください。
ja.LowSpace=空き容量が足りません。このバージョンには約 %1 GB が必要ですが、空きは %2 GB です。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

; 改名前是 EasyCover：升級時清掉舊的執行檔與捷徑
#ifndef TestBuild
[InstallDelete]
Type: files; Name: "{app}\EasyCover.exe"
Type: files; Name: "{autoprograms}\EasyCover.lnk"
Type: files; Name: "{autodesktop}\EasyCover.lnk"
#endif

[Files]
Source: "build\Vopre.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\src\*"; DestDir: "{app}\src"; Flags: ignoreversion recursesubdirs; Excludes: "__pycache__"
Source: "..\assets\*"; DestDir: "{app}\assets"; Flags: ignoreversion
Source: "..\requirements.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "setup_env.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "torch_variant.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "gpu_check.py"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#IconName}"; Filename: "{app}\Vopre.exe"
Name: "{autodesktop}\{#IconName}"; Filename: "{app}\Vopre.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Vopre.exe"; Description: "{cm:LaunchProgram,Vopre}"; Flags: nowait postinstall skipifsilent; Check: IsReady

[UninstallDelete]
; 保留 outputs（使用者處理好的歌曲）
Type: filesandordirs; Name: "{app}\venv"
Type: filesandordirs; Name: "{app}\python"
Type: filesandordirs; Name: "{app}\ffmpeg"
Type: filesandordirs; Name: "{app}\models"
Type: filesandordirs; Name: "{app}\src"
Type: filesandordirs; Name: "{app}\_download"
Type: files; Name: "{app}\.installed"
Type: files; Name: "{app}\language.txt"
Type: files; Name: "{app}\*.log"
Type: files; Name: "{app}\ui_settings.json"

[Code]
var
  Page: TOutputProgressWizardPage;
  DevicePage: TInputOptionWizardPage;
  HasNvidia: Boolean;
  Warning: String;
  Canceled: Boolean;

function DetectNvidia: Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{sys}\cmd.exe'), '/c nvidia-smi', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

procedure InitializeWizard;
var
  QuietDev: String;
begin
  HasNvidia := DetectNvidia;
  DevicePage := CreateInputOptionPage(wpSelectDir, CustomMessage('DeviceTitle'), CustomMessage('DeviceSub'),
    CustomMessage('DeviceHelp'), True, False);
  if HasNvidia then
    DevicePage.Add(CustomMessage('DeviceGpu'))
  else
    DevicePage.Add(CustomMessage('DeviceGpu') + ' ' + CustomMessage('NoNvidia'));
  DevicePage.Add(CustomMessage('DeviceDml'));
  DevicePage.Add(CustomMessage('DeviceCpu'));
  DevicePage.CheckListBox.ItemEnabled[0] := HasNvidia;
  // 不預選。靜默安裝沒有畫面可選，改看 /DEVICE=（預設 dml 或 cpu）
  DevicePage.SelectedValueIndex := -1;
  if WizardSilent then
  begin
    QuietDev := ExpandConstant('{param:DEVICE|dml}');
    if HasNvidia and ((CompareText(QuietDev, 'gpu') = 0) or (CompareText(QuietDev, 'cuda') = 0)) then
      DevicePage.SelectedValueIndex := 0
    else if CompareText(QuietDev, 'cpu') = 0 then
      DevicePage.SelectedValueIndex := 2
    else
      DevicePage.SelectedValueIndex := 1;
  end;
end;

// 上次裝的版本：有紀錄就用紀錄，沒有就看已裝的 PyTorch / onnxruntime-directml；第一次安裝回傳 -1（不預選）
function PreviousDeviceIndex: Integer;
var
  Saved, Packages: String;
  Found: TFindRec;
begin
  Result := -1;
  Saved := GetPreviousData('Device', '');
  Packages := WizardDirValue + '\venv\Lib\site-packages\';
  if (Saved = '') and FindFirst(Packages + 'onnxruntime_directml-*.dist-info', Found) then
  begin
    Saved := 'dml';
    FindClose(Found);
  end
  else if (Saved = '') and FindFirst(Packages + 'torch-*.dist-info', Found) then
  begin
    if Pos('+cu', Found.Name) > 0 then
      Saved := 'cuda'
    else
      Saved := 'cpu';
    FindClose(Found);
  end;
  if ((Saved = 'cuda') or (Saved = 'gpu')) and HasNvidia then
    Result := 0
  else if Saved = 'dml' then
    Result := 1
  else if Saved = 'cpu' then
    Result := 2;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = DevicePage.ID) and (DevicePage.SelectedValueIndex < 0) then
    DevicePage.SelectedValueIndex := PreviousDeviceIndex;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Free, Total: Int64;
  Need, Available: Integer;
begin
  Result := True;
  if CurPageID <> DevicePage.ID then
    Exit;
  if DevicePage.SelectedValueIndex < 0 then
  begin
    MsgBox(CustomMessage('PickDevice'), mbInformation, MB_OK);
    Result := False;
    Exit;
  end;
  if DevicePage.SelectedValueIndex = 0 then
    Need := {#GpuFree}
  else if DevicePage.SelectedValueIndex = 1 then
    Need := {#DmlFree}
  else
    Need := {#CpuFree};
  // 已經裝過（換版本）時，大部分空間早就占用了，不再檢查
  if DirExists(WizardDirValue + '\venv') then
    Exit;
  if GetSpaceOnDisk64(ExtractFileDrive(WizardDirValue) + '\', Free, Total) then
  begin
    Available := Free div 1073741824;
    if Available < Need then
    begin
      SuppressibleMsgBox(FmtMessage(CustomMessage('LowSpace'), [IntToStr(Need), IntToStr(Available)]), mbError, MB_OK, IDOK);
      Result := False;
    end;
  end;
end;

function DeviceName: String;
begin
  if DevicePage.SelectedValueIndex = 0 then
    Result := 'cuda'
  else if DevicePage.SelectedValueIndex = 1 then
    Result := 'dml'
  else
    Result := 'cpu';
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'Device', DeviceName);
end;

procedure OnOutput(const S: String);
var
  Rest, Number, Total: String;
  P: Integer;
begin
  if Pos('##WARN|', S) = 1 then
    Warning := Copy(S, 8, Length(S))
  else if Pos('##STEP|', S) = 1 then
  begin
    Rest := Copy(S, 8, Length(S));
    P := Pos('|', Rest);
    Number := Copy(Rest, 1, P - 1);
    Delete(Rest, 1, P);
    P := Pos('|', Rest);
    Total := Copy(Rest, 1, P - 1);
    Delete(Rest, 1, P);
    Page.SetText(FmtMessage(CustomMessage('StepText'), [Number, Total, Rest]), '');
    Page.SetProgress(StrToIntDef(Number, 1) - 1, StrToIntDef(Total, 8));
  end
  else if Trim(S) <> '' then
    Page.SetText(Page.Msg1Label.Caption, Copy(Trim(S), 1, 90));
end;

function IsReady: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\.installed'));
end;

// 安裝中的取消：結束本次安裝的腳本與它開的下載程式（只認這個安裝資料夾的腳本）
procedure CancelClick(Sender: TObject);
var
  Script: String;
  Code: Integer;
begin
  if MsgBox(CustomMessage('CancelAsk'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) <> IDYES then
    Exit;
  Canceled := True;
  Script := ExpandConstant('{app}\setup_env.ps1');
  StringChangeEx(Script, '''', '''''', True);
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -Command "Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.Name -eq ''powershell.exe'' -and $_.CommandLine -and $_.CommandLine.Contains(''' +
    Script + ''') } | ForEach-Object { taskkill /T /F /PID $_.ProcessId }"',
    '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

// 腳本在背景執行、這裡輪詢紀錄檔：用 Exec 等待的話整個視窗會被停用，取消鈕點不到
function RunSetup: Boolean;
var
  Log, Done, Command: String;
  Lines: TArrayOfString;
  Code, Seen, I: Integer;
begin
  Result := False;
  Log := ExpandConstant('{app}\install.log');
  Done := ExpandConstant('{app}\install.done');
  DeleteFile(Log);
  DeleteFile(Done);
  Command := '"' + ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe') + '"' +
    ExpandConstant(' -NoProfile -ExecutionPolicy Bypass -File "{app}\setup_env.ps1" -AppDir "{app}" -Language {language} -Device ') + DeviceName +
    ' > "' + Log + '" 2>&1 && (echo ok> "' + Done + '") || (echo fail> "' + Done + '")';
  if not Exec(ExpandConstant('{cmd}'), '/S /C "' + Command + '"', '', SW_HIDE, ewNoWait, Code) then
    Exit;
  Seen := 0;
  repeat
    Sleep(200);
    if LoadStringsFromLockedFile(Log, Lines) then
    begin
      // 最後一行可能還沒寫完，留到下一輪
      for I := Seen to GetArrayLength(Lines) - 2 do
        OnOutput(Lines[I]);
      if GetArrayLength(Lines) > 1 then
        Seen := GetArrayLength(Lines) - 1;
    end;
    // 更新畫面時才會處理滑鼠點擊
    Page.SetProgress(Page.ProgressBar.Position, Page.ProgressBar.Max);
  until FileExists(Done) or Canceled;
  if not Canceled and LoadStringsFromLockedFile(Log, Lines) then
    for I := Seen to GetArrayLength(Lines) - 1 do
      OnOutput(Lines[I]);
  Result := not Canceled and LoadStringsFromLockedFile(Done, Lines) and (GetArrayLength(Lines) > 0) and (Trim(Lines[0]) = 'ok');
  DeleteFile(Done);
end;

procedure SetUpEnvironment;
var
  Code: Integer;
  Ok: Boolean;
  Button: TNewButton;
begin
  Page := CreateOutputProgressPage(CustomMessage('PrepareTitle'), CustomMessage('PrepareText'));
  Button := TNewButton.Create(Page);
  Button.Parent := Page.Surface;
  Button.Caption := SetupMessage(msgButtonCancel);
  Button.SetBounds(Page.SurfaceWidth - ScaleX(90), Page.SurfaceHeight - ScaleY(30), ScaleX(90), ScaleY(26));
  Button.OnClick := @CancelClick;
  Page.Show;
  try
    repeat
      Ok := RunSetup;
      if Canceled then
      begin
        SuppressibleMsgBox(CustomMessage('Cancelled'), mbInformation, MB_OK, IDOK);
        Break;
      end;
      if Ok then
      begin
        if Warning <> '' then
          SuppressibleMsgBox(Warning, mbInformation, MB_OK, IDOK);
        Break;
      end;
    until SuppressibleMsgBox(
      CustomMessage('FailText') + #13#10 +
      FmtMessage(CustomMessage('DetailText'), [ExpandConstant('{app}\install.log')]),
      mbError, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY;
  finally
    Page.Hide;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    // 程式介面沿用安裝時選的語言
    SaveStringToFile(ExpandConstant('{app}\language.txt'), ActiveLanguage, False);
    SetUpEnvironment;
  end;
end;
