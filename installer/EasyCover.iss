; EasyCover 安裝精靈。用 installer\build.ps1 建置。
#define AppVersion "1.1.0"

[Setup]
AppId={{8E0B7C52-3B0E-4E55-9E0B-6B6A1D7E4C11}
AppName=EasyCover
AppVersion={#AppVersion}
AppPublisher=resin0000
; 裝在使用者自己的資料夾：不需要系統管理員，程式也能在旁邊寫入模型與成品
DefaultDirName={localappdata}\Programs\EasyCover
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=build
OutputBaseFilename=EasyCover_Setup
SetupIconFile=..\assets\favicon.ico
UninstallDisplayIcon={app}\EasyCover.exe
WizardStyle=modern
; 每次都先讓使用者選語言
ShowLanguageDialog=yes
UsePreviousLanguage=no
Compression=lzma2
SolidCompression=yes
; 實際占用主要是安裝時下載的套件與模型
ExtraDiskSpaceRequired=8589934592

[Languages]
Name: "zhtw"; MessagesFile: "ChineseTraditional.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"

[CustomMessages]
zhtw.PrepareTitle=正在準備 EasyCover
zhtw.PrepareText=需要下載數 GB 的套件與模型，請保持網路連線。
zhtw.StepText=步驟 %1 / %2：%3
zhtw.FailText=安裝沒有完成。請確認網路連線與硬碟空間後按「重試」，已下載的部分會保留。
zhtw.DetailText=詳細訊息：%1
en.PrepareTitle=Preparing EasyCover
en.PrepareText=Several GB of packages and models will be downloaded. Please stay online.
en.StepText=Step %1 of %2: %3
en.FailText=Setup did not finish. Check your internet connection and disk space, then press Retry. Downloaded parts are kept.
en.DetailText=Details: %1
ja.PrepareTitle=EasyCover を準備しています
ja.PrepareText=数 GB のパッケージとモデルをダウンロードします。ネット接続を保ってください。
ja.StepText=ステップ %1 / %2：%3
ja.FailText=セットアップが完了しませんでした。ネット接続と空き容量を確認して「再試行」を押してください。ダウンロード済みの分は残ります。
ja.DetailText=詳細：%1

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "build\EasyCover.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\src\*"; DestDir: "{app}\src"; Flags: ignoreversion recursesubdirs; Excludes: "__pycache__"
Source: "..\assets\*"; DestDir: "{app}\assets"; Flags: ignoreversion
Source: "..\requirements.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "setup_env.ps1"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\EasyCover"; Filename: "{app}\EasyCover.exe"
Name: "{autodesktop}\EasyCover"; Filename: "{app}\EasyCover.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\EasyCover.exe"; Description: "{cm:LaunchProgram,EasyCover}"; Flags: nowait postinstall skipifsilent; Check: IsReady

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

procedure OnOutput(const S: String; const Error, FirstLine: Boolean);
var
  Rest, Number, Total: String;
  P: Integer;
begin
  SaveStringToFile(ExpandConstant('{app}\install.log'), Utf8Encode(S) + #13#10, True);
  if Pos('##STEP|', S) = 1 then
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

procedure SetUpEnvironment;
var
  Code: Integer;
  Ok: Boolean;
begin
  Page := CreateOutputProgressPage(CustomMessage('PrepareTitle'), CustomMessage('PrepareText'));
  Page.Show;
  try
    repeat
      DeleteFile(ExpandConstant('{app}\install.log'));
      Ok := ExecAndLogOutput(
        ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
        ExpandConstant('-NoProfile -ExecutionPolicy Bypass -File "{app}\setup_env.ps1" -AppDir "{app}" -Language {language}'),
        '', SW_HIDE, ewWaitUntilTerminated, Code, @OnOutput) and (Code = 0);
      if Ok then
        Break;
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
