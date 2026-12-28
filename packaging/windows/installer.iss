; setup.exe for one user, no administrator rights:
;   iscc /DVersion=4.0.0 packaging\windows\installer.iss   (after cargo build --release)
#ifndef Version
  #error Pass /DVersion=x.y.z
#endif

[Setup]
AppId={{6C0B0E5E-2F2B-4C1B-9B7B-3F5D9A1E7C44}
AppName=DeskWidgets
AppVersion={#Version}
AppPublisher=DeskWidgets contributors
AppPublisherURL=https://github.com/T0ks1k24/DeskWidgets
DefaultDirName={localappdata}\Programs\DeskWidgets
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\..\LICENSE
UninstallDisplayIcon={app}\deskwidgets.exe
OutputDir=..\..\dist
OutputBaseFilename=DeskWidgets-{#Version}-windows-x86_64-setup
Compression=lzma2
SolidCompression=yes

[Files]
Source: "..\..\target\release\deskwidgets.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"
Source: "..\..\README.md"; DestDir: "{app}"

[Icons]
Name: "{userprograms}\DeskWidgets"; Filename: "{app}\deskwidgets.exe"; Parameters: "gallery"

[Registry]
; the service writes the autostart value; only remove it with the program
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "DeskWidgets"; ValueType: none; Flags: dontcreatekey uninsdeletevalue

[Run]
; the gallery sets up autostart on its first start and starts the service
Filename: "{app}\deskwidgets.exe"; Parameters: "gallery"; Description: "DeskWidgets"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\deskwidgets.exe"; Parameters: "quit"; Flags: runhidden; RunOnceId: "StopService"

[Code]
// an upgrade cannot replace the program while the service runs
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\deskwidgets.exe')) then
  begin
    Exec(ExpandConstant('{app}\deskwidgets.exe'), 'quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Sleep(1500);
  end;
  Result := '';
end;
