; terminal-code — Inno Setup script
; Compile with Inno Setup 6 (ISCC.exe installer.iss) to produce
; TerminalCode-1.0.0-setup.exe. ISCC is not installed on this machine,
; so this script ships ready-to-compile alongside install.ps1.

#define MyAppName "TerminalCode"
#define MyAppVersion "1.0.0"
#define MyAppExeName "terminal-code.exe"

[Setup]
AppId={{8E1F4B7C-52A0-4C1E-9B8D-3A6C0D91F2E4}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher=TerminalCode Contributors
; License page: the MIT license text is shown and must be accepted.
LicenseFile=LICENSE-MIT.txt
; Destination page: user can freely change the install directory.
DisableDirPage=no
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
OutputDir=.
OutputBaseFilename=TerminalCode-{#MyAppVersion}-setup
Compression=lzma2
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
UninstallDisplayIcon={app}\{#MyAppExeName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "terminal-code.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE-MIT.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{userdocs}"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{userdocs}"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional icons:"
Name: "addpath"; Description: "Add {#MyAppName} to the user PATH"; GroupDescription: "Other:"

[Code]
procedure EnvAddPath(Path: string);
var
  Paths: string;
begin
  RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Paths);
  if Pos(';' + Uppercase(Path) + ';', ';' + Uppercase(Paths) + ';') > 0 then exit;
  Paths := Paths + ';' + Path + ';';
  RegWriteStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Paths);
end;

procedure EnvRemovePath(Path: string);
var
  Paths: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Paths) then exit;
  P := Pos(Uppercase(';' + Path + ';'), ';' + Uppercase(Paths) + ';');
  if P = 0 then exit;
  Delete(Paths, P - 1, Length(Path) + 1);
  RegWriteStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Paths);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    if IsTaskSelected('addpath') then
      EnvAddPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    EnvRemovePath(ExpandConstant('{app}'));
end;
