; Inno Setup script: installs pptview / xlsx-viewer / docx-viewer together,
; adds the install folder to PATH and associates .pptx/.xlsx/.docx (and friends).
;
; Build (Inno Setup 6):
;   iscc /DAppVersion=1.2.3 /DNumVersion=1.2.3.0 /DBinDir=..\dist installer\OfficeViewers.iss
; BinDir must contain pptview.exe, xlsx-viewer.exe and docx-viewer.exe.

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

#define AppName "Office Viewers"
#define AppPublisher "Absolute-Value"
#define AppURL "https://github.com/Absolute-Value/office-viewers"

[Setup]
AppId={{6E1B7C52-3F0A-4C8E-9B57-0F5D2A7C9E41}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}/releases
DefaultDirName={autopf}\OfficeViewers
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
OutputBaseFilename=OfficeViewers-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\pptview.exe
UninstallDisplayName={#AppName}
VersionInfoVersion={#NumVersion}
VersionInfoDescription={#AppName} Setup

[Languages]
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ja.TaskAssoc=pptx / xlsx / docx などをダブルクリックでこのビューアで開く
en.TaskAssoc=Open pptx / xlsx / docx files with these viewers on double-click
ja.TaskPath=インストール先を PATH に追加する（コマンドラインから pptview / xlsx-viewer / docx-viewer を実行できます）
en.TaskPath=Add the install folder to PATH (run pptview / xlsx-viewer / docx-viewer from the command line)
ja.GroupOther=その他:
en.GroupOther=Other:
ja.PptName=PowerPoint プレゼンテーション
en.PptName=PowerPoint Presentation
ja.XlsName=Excel ワークシート
en.XlsName=Excel Worksheet
ja.DocName=Word 文書
en.DocName=Word Document
ja.PptApp=PPTX ビューア (pptview)
en.PptApp=PPTX Viewer (pptview)
ja.XlsApp=XLSX ビューア (xlsx-viewer)
en.XlsApp=XLSX Viewer (xlsx-viewer)
ja.DocApp=DOCX ビューア (docx-viewer)
en.DocApp=DOCX Viewer (docx-viewer)
ja.AppDesc=軽量な Office ファイルビューア（閲覧専用）
en.AppDesc=Lightweight Office file viewer (read-only)

[Tasks]
Name: "assoc"; Description: "{cm:TaskAssoc}"
Name: "addtopath"; Description: "{cm:TaskPath}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#BinDir}\pptview.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\xlsx-viewer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\docx-viewer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "icons\*.ico"; DestDir: "{app}\icons"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}\{cm:PptApp}"; Filename: "{app}\pptview.exe"; IconFilename: "{app}\icons\pptx.ico"
Name: "{autoprograms}\{#AppName}\{cm:XlsApp}"; Filename: "{app}\xlsx-viewer.exe"; IconFilename: "{app}\icons\xlsx.ico"
Name: "{autoprograms}\{#AppName}\{cm:DocApp}"; Filename: "{app}\docx-viewer.exe"; IconFilename: "{app}\icons\docx.ico"
Name: "{autoprograms}\{#AppName}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{cm:PptApp}"; Filename: "{app}\pptview.exe"; IconFilename: "{app}\icons\pptx.ico"; Tasks: desktopicon
Name: "{autodesktop}\{cm:XlsApp}"; Filename: "{app}\xlsx-viewer.exe"; IconFilename: "{app}\icons\xlsx.ico"; Tasks: desktopicon
Name: "{autodesktop}\{cm:DocApp}"; Filename: "{app}\docx-viewer.exe"; IconFilename: "{app}\icons\docx.ico"; Tasks: desktopicon

[Registry]
; HKA = HKCU for a per-user install, HKLM for an all-users install.

; ---- ProgIDs (file types) ----
Root: HKA; Subkey: "Software\Classes\OfficeViewers.Presentation"; ValueType: string; ValueName: ""; ValueData: "{cm:PptName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\OfficeViewers.Presentation\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\icons\pptx.ico"
Root: HKA; Subkey: "Software\Classes\OfficeViewers.Presentation\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\pptview.exe"" ""%1"""

Root: HKA; Subkey: "Software\Classes\OfficeViewers.Workbook"; ValueType: string; ValueName: ""; ValueData: "{cm:XlsName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\OfficeViewers.Workbook\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\icons\xlsx.ico"
Root: HKA; Subkey: "Software\Classes\OfficeViewers.Workbook\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\xlsx-viewer.exe"" ""%1"""

Root: HKA; Subkey: "Software\Classes\OfficeViewers.Document"; ValueType: string; ValueName: ""; ValueData: "{cm:DocName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\OfficeViewers.Document\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\icons\docx.ico"
Root: HKA; Subkey: "Software\Classes\OfficeViewers.Document\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\docx-viewer.exe"" ""%1"""

; ---- Always listed under "Open with" ----
Root: HKA; Subkey: "Software\Classes\.pptx\OpenWithProgids"; ValueType: string; ValueName: "OfficeViewers.Presentation"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.pptm\OpenWithProgids"; ValueType: string; ValueName: "OfficeViewers.Presentation"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ppsx\OpenWithProgids"; ValueType: string; ValueName: "OfficeViewers.Presentation"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.xlsx\OpenWithProgids"; ValueType: string; ValueName: "OfficeViewers.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.xlsm\OpenWithProgids"; ValueType: string; ValueName: "OfficeViewers.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.docx\OpenWithProgids"; ValueType: string; ValueName: "OfficeViewers.Document"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.docm\OpenWithProgids"; ValueType: string; ValueName: "OfficeViewers.Document"; ValueData: ""; Flags: uninsdeletevalue

; ---- Default handler (double-click). Removed on uninstall by [Code] only if still ours. ----
Root: HKA; Subkey: "Software\Classes\.pptx"; ValueType: string; ValueName: ""; ValueData: "OfficeViewers.Presentation"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pptm"; ValueType: string; ValueName: ""; ValueData: "OfficeViewers.Presentation"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.ppsx"; ValueType: string; ValueName: ""; ValueData: "OfficeViewers.Presentation"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.xlsx"; ValueType: string; ValueName: ""; ValueData: "OfficeViewers.Workbook"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.xlsm"; ValueType: string; ValueName: ""; ValueData: "OfficeViewers.Workbook"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.docx"; ValueType: string; ValueName: ""; ValueData: "OfficeViewers.Document"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.docm"; ValueType: string; ValueName: ""; ValueData: "OfficeViewers.Document"; Tasks: assoc

; ---- "Open with" display names / supported types ----
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{cm:PptApp}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe\SupportedTypes"; ValueType: string; ValueName: ".pptx"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe\SupportedTypes"; ValueType: string; ValueName: ".pptm"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe\SupportedTypes"; ValueType: string; ValueName: ".ppsx"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\pptview.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\pptview.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{cm:XlsApp}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsx"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsm"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\xlsx-viewer.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\xlsx-viewer.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Applications\docx-viewer.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{cm:DocApp}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\docx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".docx"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\docx-viewer.exe\SupportedTypes"; ValueType: string; ValueName: ".docm"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\docx-viewer.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\docx-viewer.exe"" ""%1"""

; ---- Shown in Settings > Apps > Default apps ----
Root: HKA; Subkey: "Software\OfficeViewers"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\OfficeViewers\pptview\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{cm:PptApp}"
Root: HKA; Subkey: "Software\OfficeViewers\pptview\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:AppDesc}"
Root: HKA; Subkey: "Software\OfficeViewers\pptview\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pptx"; ValueData: "OfficeViewers.Presentation"
Root: HKA; Subkey: "Software\OfficeViewers\pptview\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pptm"; ValueData: "OfficeViewers.Presentation"
Root: HKA; Subkey: "Software\OfficeViewers\pptview\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ppsx"; ValueData: "OfficeViewers.Presentation"
Root: HKA; Subkey: "Software\OfficeViewers\xlsx-viewer\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{cm:XlsApp}"
Root: HKA; Subkey: "Software\OfficeViewers\xlsx-viewer\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:AppDesc}"
Root: HKA; Subkey: "Software\OfficeViewers\xlsx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xlsx"; ValueData: "OfficeViewers.Workbook"
Root: HKA; Subkey: "Software\OfficeViewers\xlsx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xlsm"; ValueData: "OfficeViewers.Workbook"
Root: HKA; Subkey: "Software\OfficeViewers\docx-viewer\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{cm:DocApp}"
Root: HKA; Subkey: "Software\OfficeViewers\docx-viewer\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:AppDesc}"
Root: HKA; Subkey: "Software\OfficeViewers\docx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".docx"; ValueData: "OfficeViewers.Document"
Root: HKA; Subkey: "Software\OfficeViewers\docx-viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".docm"; ValueData: "OfficeViewers.Document"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "OfficeViewers.pptview"; ValueData: "Software\OfficeViewers\pptview\Capabilities"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "OfficeViewers.xlsx-viewer"; ValueData: "Software\OfficeViewers\xlsx-viewer\Capabilities"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "OfficeViewers.docx-viewer"; ValueData: "Software\OfficeViewers\docx-viewer\Capabilities"; Flags: uninsdeletevalue

[UninstallDelete]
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
    UnsetDefault('.pptx', 'OfficeViewers.Presentation');
    UnsetDefault('.pptm', 'OfficeViewers.Presentation');
    UnsetDefault('.ppsx', 'OfficeViewers.Presentation');
    UnsetDefault('.xlsx', 'OfficeViewers.Workbook');
    UnsetDefault('.xlsm', 'OfficeViewers.Workbook');
    UnsetDefault('.docx', 'OfficeViewers.Document');
    UnsetDefault('.docm', 'OfficeViewers.Document');
  end;
end;
