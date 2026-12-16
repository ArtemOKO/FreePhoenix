; Per-user installer. Run through build.ps1, which passes AppVersion.
#ifndef AppVersion
  #error Pass /DAppVersion=x.y.z
#endif

[Setup]
; Never change AppId: updates find the installed copy by it.
AppId={{6E0E7C0B-3F0C-4B8E-9C55-0B7E8E6C9F21}
AppName=FreePhoenix
AppVersion={#AppVersion}
AppVerName=FreePhoenix {#AppVersion}
AppPublisher=FreePhoenix contributors
AppPublisherURL=https://github.com/ArtemOKO/FreePhoenix
AppSupportURL=https://github.com/ArtemOKO/FreePhoenix/issues
VersionInfoVersion={#AppVersion}
; No administrator rights: installs to %LOCALAPPDATA%\Programs.
PrivilegesRequired=lowest
DefaultDirName={autopf}\FreePhoenix
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
CloseApplications=yes
WizardStyle=modern
SetupIconFile=..\..\assets\icon\freephoenix.ico
UninstallDisplayIcon={app}\freephoenix.exe
Compression=lzma2
SolidCompression=yes
OutputDir=..\..\dist
OutputBaseFilename=FreePhoenix-{#AppVersion}-windows-x64-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\target\release\freephoenix.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\FreePhoenix"; Filename: "{app}\freephoenix.exe"
Name: "{autodesktop}\FreePhoenix"; Filename: "{app}\freephoenix.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\freephoenix.exe"; Description: "{cm:LaunchProgram,FreePhoenix}"; Flags: nowait postinstall skipifsilent
