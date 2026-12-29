; Inno Setup script: installs pptview / xlsx-viewer / docx-viewer together,
; adds the install folder to PATH and associates .pptx/.xlsx/.docx (and friends).
;
; Build (Inno Setup 6):
;   iscc /DAppVersion=1.2.3 /DNumVersion=1.2.3.0 /DBinDir=..\dist installer\PXDViewers.iss
; BinDir must contain pptview.exe, xlsx-viewer.exe, docx-viewer.exe and THIRD_PARTY_LICENSES.txt
; (python scripts/third-party-licenses.py).

#ifndef AppVersion
  #define AppVersion "dev"
#endif
; Numeric x.y.z.w version for the setup exe's version resource
#ifndef NumVersion
  #define NumVersion "0.0.0.0"
#endif
#ifndef BinDir
  #define BinDir "..\dist"
#endif
#ifndef OutDir
  #define OutDir "..\out"
#endif

#define AppName "PXD Viewers"
#define AppPublisher "Absolute-Value"
#define AppURL "https://github.com/Absolute-Value/pxd-viewers"

[Setup]
AppId={{DDBEC379-9E65-40DD-AD29-EE6A06E6E8A0}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}/releases
DefaultDirName={autopf}\PXDViewers
DisableProgramGroupPage=yes
DefaultGroupName={#AppName}
; Per-user install by default (no admin rights); the user may choose "all users" instead.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
ChangesAssociations=yes
ChangesEnvironment=yes
CloseApplications=yes
OutputDir={#OutDir}
OutputBaseFilename=PXDViewers-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\icons\app.ico
SetupIconFile=icons\app.ico
LicenseFile=..\LICENSE.txt
AppCopyright=Copyright (c) Absolute-Value. CC BY-ND 4.0
VersionInfoCompany=Absolute-Value
VersionInfoCopyright=Copyright (c) Absolute-Value. CC BY-ND 4.0
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#NumVersion}
UninstallDisplayName={#AppName}
VersionInfoVersion={#NumVersion}
VersionInfoDescription={#AppName} Setup

[Languages]
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ja.TaskAssoc=pptx / xlsx / docx などをダブルクリックでこのビューアで開く
en.TaskAssoc=Open pptx / xlsx / docx files with these viewers on double-click
ja.TaskUpdate=起動時に新しいバージョンを確認する（GitHub に接続します）
en.TaskUpdate=Check for a new version at start-up (connects to GitHub)
ja.TaskPath=インストール先を PATH に追加する（コマンドラインから pptview / xlsx-viewer / docx-viewer を実行できます）
en.TaskPath=Add the install folder to PATH (run pptview / xlsx-viewer / docx-viewer from the command line)
ja.GroupOther=その他:
en.GroupOther=Other:
ja.PptName=プレゼンテーション (.pptx)
en.PptName=Presentation (.pptx)
ja.XlsName=ワークブック (.xlsx)
en.XlsName=Workbook (.xlsx)
ja.DocName=文書 (.docx)
ja.CsvName=CSV ファイル
en.DocName=Document (.docx)
en.CsvName=CSV file
ja.PptApp=PPTX ビューア (pptview)
en.PptApp=PPTX Viewer (pptview)
ja.XlsApp=XLSX ビューア (xlsx-viewer)
en.XlsApp=XLSX Viewer (xlsx-viewer)
ja.DocApp=DOCX ビューア (docx-viewer)
en.DocApp=DOCX Viewer (docx-viewer)
ja.AppDesc=軽量な pptx / xlsx / docx ビューア（閲覧専用）
en.AppDesc=Lightweight pptx / xlsx / docx viewer (read-only)

[Tasks]
Name: "assoc"; Description: "{cm:TaskAssoc}"
Name: "addtopath"; Description: "{cm:TaskPath}"
Name: "autoupdate"; Description: "{cm:TaskUpdate}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#BinDir}\pptview.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\xlsx-viewer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\docx-viewer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "icons\*.ico"; DestDir: "{app}\icons"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\THIRD_PARTY_LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}\{cm:PptApp}"; Filename: "{app}\pptview.exe"; IconFilename: "{app}\icons\pptx.ico"
Name: "{autoprograms}\{#AppName}\{cm:XlsApp}"; Filename: "{app}\xlsx-viewer.exe"; IconFilename: "{app}\icons\xlsx.ico"
Name: "{autoprograms}\{#AppName}\{cm:DocApp}"; Filename: "{app}\docx-viewer.exe"; IconFilename: "{app}\icons\docx.ico"
Name: "{autoprograms}\{#AppName}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"; IconFilename: "{app}\icons\app.ico"
Name: "{autodesktop}\{cm:PptApp}"; Filename: "{app}\pptview.exe"; IconFilename: "{app}\icons\pptx.ico"; Tasks: desktopicon
Name: "{autodesktop}\{cm:XlsApp}"; Filename: "{app}\xlsx-viewer.exe"; IconFilename: "{app}\icons\xlsx.ico"; Tasks: desktopicon
Name: "{autodesktop}\{cm:DocApp}"; Filename: "{app}\docx-viewer.exe"; IconFilename: "{app}\icons\docx.ico"; Tasks: desktopicon

[Registry]
; HKA = HKCU for a per-user install, HKLM for an all-users install.

; ---- ProgIDs (file types) ----
Root: HKA; Subkey: "Software\Classes\PXDViewers.Presentation"; ValueType: string; ValueName: ""; ValueData: "{cm:PptName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\PXDViewers.Presentation\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\icons\pptx.ico"
Root: HKA; Subkey: "Software\Classes\PXDViewers.Presentation\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\pptview.exe"" ""%1"""

Root: HKA; Subkey: "Software\Classes\PXDViewers.Workbook"; ValueType: string; ValueName: ""; ValueData: "{cm:XlsName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\PXDViewers.Workbook\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\icons\xlsx.ico"
Root: HKA; Subkey: "Software\Classes\PXDViewers.Workbook\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\xlsx-viewer.exe"" ""%1"""

Root: HKA; Subkey: "Software\Classes\PXDViewers.Document"; ValueType: string; ValueName: ""; ValueData: "{cm:DocName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\PXDViewers.Document\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\icons\docx.ico"
Root: HKA; Subkey: "Software\Classes\PXDViewers.Document\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\docx-viewer.exe"" ""%1"""

Root: HKA; Subkey: "Software\Classes\PXDViewers.Csv"; ValueType: string; ValueName: ""; ValueData: "{cm:CsvName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\PXDViewers.Csv\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\icons\xlsx.ico"
Root: HKA; Subkey: "Software\Classes\PXDViewers.Csv\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\xlsx-viewer.exe"" ""%1"""

; ---- Always listed under "Open with" ----
; .csv / .tsv only here: many people open them in a spreadsheet or text editor, so they never become the default.
Root: HKA; Subkey: "Software\Classes\.csv\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Csv"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.tsv\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Csv"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.pptx\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Presentation"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.pptm\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Presentation"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ppsx\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Presentation"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.xlsx\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.xlsm\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.docx\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Document"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.docm\OpenWithProgids"; ValueType: string; ValueName: "PXDViewers.Document"; ValueData: ""; Flags: uninsdeletevalue

; ---- Default handler (double-click). Removed on uninstall by [Code] only if still ours. ----
Root: HKA; Subkey: "Software\Classes\.pptx"; ValueType: string; ValueName: ""; ValueData: "PXDViewers.Presentation"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pptm"; ValueType: string; ValueName: ""; ValueData: "PXDViewers.Presentation"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.ppsx"; ValueType: string; ValueName: ""; ValueData: "PXDViewers.Presentation"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.xlsx"; ValueType: string; ValueName: ""; ValueData: "PXDViewers.Workbook"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.xlsm"; ValueType: string; ValueName: ""; ValueData: "PXDViewers.Workbook"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.docx"; ValueType: string; ValueName: ""; ValueData: "PXDViewers.Document"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.docm"; ValueType: string; ValueName: ""; ValueData: "PXDViewers.Document"; Tasks: assoc

; ---- "Open with" display names / supported types ----
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{cm:PptApp}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe\SupportedTypes"; ValueType: string; ValueName: ".pptx"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe\SupportedTypes"; ValueType: string; ValueName: ".pptm"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe\SupportedTypes"; ValueType: string; ValueName: ".ppsx"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\pptview.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{cm:XlsApp}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsx"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsm"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".csv"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".tsv"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\xlsx-viewer.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Applications\docx-viewer.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{cm:DocApp}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\docx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".docx"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\docx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".docm"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\docx-viewer.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\docx-viewer.exe"" ""%1"""

; ---- Update check at start-up (read by the viewers; see common/pxd-update) ----
Root: HKA; Subkey: "Software\PXDViewers"; ValueType: dword; ValueName: "CheckUpdates"; ValueData: 1; Tasks: autoupdate
Root: HKA; Subkey: "Software\PXDViewers"; ValueType: dword; ValueName: "CheckUpdates"; ValueData: 0; Tasks: not autoupdate

; ---- Shown in Settings > Apps > Default apps ----
Root: HKA; Subkey: "Software\PXDViewers"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\PXDViewers\pptview\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{cm:PptApp}"
Root: HKA; Subkey: "Software\PXDViewers\pptview\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:AppDesc}"
Root: HKA; Subkey: "Software\PXDViewers\pptview\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pptx"; ValueData: "PXDViewers.Presentation"
Root: HKA; Subkey: "Software\PXDViewers\pptview\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pptm"; ValueData: "PXDViewers.Presentation"
Root: HKA; Subkey: "Software\PXDViewers\pptview\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ppsx"; ValueData: "PXDViewers.Presentation"
Root: HKA; Subkey: "Software\PXDViewers\xlsx-viewer\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{cm:XlsApp}"
Root: HKA; Subkey: "Software\PXDViewers\xlsx-viewer\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:AppDesc}"
Root: HKA; Subkey: "Software\PXDViewers\xlsx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xlsx"; ValueData: "PXDViewers.Workbook"
Root: HKA; Subkey: "Software\PXDViewers\xlsx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xlsm"; ValueData: "PXDViewers.Workbook"
Root: HKA; Subkey: "Software\PXDViewers\xlsx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".csv"; ValueData: "PXDViewers.Csv"
Root: HKA; Subkey: "Software\PXDViewers\xlsx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tsv"; ValueData: "PXDViewers.Csv"
Root: HKA; Subkey: "Software\PXDViewers\docx-viewer\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{cm:DocApp}"
Root: HKA; Subkey: "Software\PXDViewers\docx-viewer\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:AppDesc}"
Root: HKA; Subkey: "Software\PXDViewers\docx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".docx"; ValueData: "PXDViewers.Document"
Root: HKA; Subkey: "Software\PXDViewers\docx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".docm"; ValueData: "PXDViewers.Document"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "PXDViewers.pptview"; ValueData: "Software\PXDViewers\pptview\Capabilities"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "PXDViewers.xlsx-viewer"; ValueData: "Software\PXDViewers\xlsx-viewer\Capabilities"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "PXDViewers.docx-viewer"; ValueData: "Software\PXDViewers\docx-viewer\Capabilities"; Flags: uninsdeletevalue

[Run]
; After an update started from a viewer (/RELAUNCH=<exe> [/OPEN=<file>]): open it again, as the user.
Filename: "{app}\{param:RELAUNCH|}"; Parameters: """{param:OPEN|}"""; Flags: nowait runasoriginaluser; Check: Relaunch(True)
Filename: "{app}\{param:RELAUNCH|}"; Flags: nowait runasoriginaluser; Check: Relaunch(False)

[UninstallDelete]
; update check result
Type: files; Name: "{localappdata}\PXDViewers\update-check.txt"
Type: dirifempty; Name: "{localappdata}\PXDViewers"
; WebView2 profile created by docx-viewer at run time
Type: filesandordirs; Name: "{localappdata}\docx-viewer\WebView2"
Type: dirifempty; Name: "{localappdata}\docx-viewer"

[Code]
const
  UserEnvKey = 'Environment';
  SystemEnvKey = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

function RootKey: Integer;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function EnvKey: String;
begin
  if IsAdminInstallMode then
    Result := SystemEnvKey
  else
    Result := UserEnvKey;
end;

function SameDir(A, B: String): Boolean;
begin
  Result := CompareText(RemoveBackslashUnlessRoot(Trim(A)), RemoveBackslashUnlessRoot(Trim(B))) = 0;
end;

{ Returns the ;-separated list without the entries equal to Dir; Found tells whether there was one. }
function PathWithout(Paths, Dir: String; var Found: Boolean): String;
var
  Rest, Item: String;
  P: Integer;
begin
  Result := '';
  Found := False;
  Rest := Paths;
  while Rest <> '' do
  begin
    P := Pos(';', Rest);
    if P = 0 then
    begin
      Item := Rest;
      Rest := '';
    end else
    begin
      Item := Copy(Rest, 1, P - 1);
      Rest := Copy(Rest, P + 1, Length(Rest));
    end;
    if SameDir(Item, Dir) then
      Found := True
    else if Item <> '' then
    begin
      if Result <> '' then
        Result := Result + ';';
      Result := Result + Item;
    end;
  end;
end;

procedure AddToPath(Dir: String);
var
  Paths: String;
  Found: Boolean;
begin
  if not RegQueryStringValue(RootKey, EnvKey, 'Path', Paths) then
    Paths := '';
  PathWithout(Paths, Dir, Found);
  if Found then
    Exit;
  if (Paths <> '') and (Copy(Paths, Length(Paths), 1) <> ';') then
    Paths := Paths + ';';
  Paths := Paths + Dir;
  if not RegWriteExpandStringValue(RootKey, EnvKey, 'Path', Paths) then
    Log('Failed to update PATH');
end;

procedure RemoveFromPath(Dir: String);
var
  Paths, NewPaths: String;
  Found: Boolean;
begin
  if not RegQueryStringValue(RootKey, EnvKey, 'Path', Paths) then
    Exit;
  NewPaths := PathWithout(Paths, Dir, Found);
  if not Found then
    Exit;
  if (NewPaths = '') and not IsAdminInstallMode then
    RegDeleteValue(RootKey, EnvKey, 'Path')
  else
    RegWriteExpandStringValue(RootKey, EnvKey, 'Path', NewPaths);
end;

{ Restore the default handler only where it still points to us. }
procedure UnsetDefault(Ext, ProgId: String);
var
  Key, Current: String;
begin
  Key := 'Software\Classes\' + Ext;
  if RegQueryStringValue(RootKey, Key, '', Current) and (CompareText(Current, ProgId) = 0) then
    RegDeleteValue(RootKey, Key, '');
end;

{ Relaunch only one of our own viewers; WithFile selects the entry with or without a document. }
function Relaunch(WithFile: Boolean): Boolean;
var
  Exe: String;
begin
  Exe := Lowercase(ExpandConstant('{param:RELAUNCH|}'));
  Result := ((Exe = 'pptview.exe') or (Exe = 'xlsx-viewer.exe') or (Exe = 'docx-viewer.exe'))
    and ((ExpandConstant('{param:OPEN|}') <> '') = WithFile);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if WizardIsTaskSelected('addtopath') then
      AddToPath(ExpandConstant('{app}'))
    else
      RemoveFromPath(ExpandConstant('{app}'));
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    RemoveFromPath(ExpandConstant('{app}'));
    UnsetDefault('.pptx', 'PXDViewers.Presentation');
    UnsetDefault('.pptm', 'PXDViewers.Presentation');
    UnsetDefault('.ppsx', 'PXDViewers.Presentation');
    UnsetDefault('.xlsx', 'PXDViewers.Workbook');
    UnsetDefault('.xlsm', 'PXDViewers.Workbook');
    UnsetDefault('.docx', 'PXDViewers.Document');
    UnsetDefault('.docm', 'PXDViewers.Document');
  end;
end;
