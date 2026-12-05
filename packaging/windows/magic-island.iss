#ifndef AppVersion
  #error AppVersion is required: pass /DAppVersion=X.Y.Z to ISCC
#endif

#define AppName "Magic Island"
#define AppExeName "magic-island.exe"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"
#define RunValueName "magic-island"

[Setup]
AppId={{D753B574-CC92-4927-984A-D266EDE2AB33}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Andrei Avsenin
VersionInfoVersion={#AppVersion}.0
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\..\crates\app\ui\assets\app.ico
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName}
OutputDir=..\..\dist
OutputBaseFilename=Magic-Island-{#AppVersion}-win-setup
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "autostart"; Description: "Start with Windows"; Flags: unchecked

[Files]
Source: "..\..\target\release\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"

[Registry]
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "{#RunValueName}"; ValueData: """{app}\{#AppExeName}"""; Tasks: autostart

[UninstallDelete]
Type: files; Name: "{app}\magic-island.old.exe"
Type: files; Name: "{app}\magic-island.new.exe"

[Code]
function OwnRunCommand(): String;
begin
  Result := '"' + ExpandConstant('{app}\{#AppExeName}') + '"';
end;

procedure RemoveOwnAutostart();
var
  Command: String;
begin
  if RegQueryStringValue(HKCU, '{#RunKey}', '{#RunValueName}', Command) then
  begin
    if SameText(Command, OwnRunCommand()) then
    begin
      RegDeleteValue(HKCU, '{#RunKey}', '{#RunValueName}');
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    RemoveOwnAutostart();
  end;
end;
