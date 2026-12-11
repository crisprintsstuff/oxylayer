#ifndef AppVersion
  #define AppVersion "0.1.1"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\target\x86_64-pc-windows-msvc\dist"
#endif
#if Pos("-", AppVersion) > 0
  #define WinVersion Copy(AppVersion, 1, Pos("-", AppVersion) - 1)
#else
  #define WinVersion AppVersion
#endif
#define RepoRoot "..\.."
#define Repository "https://github.com/crisprintsstuff/oxylayer"

[Setup]
AppId={{FF9AE5D0-22BD-4E2A-824A-A675DF434CB8}
AppName=OxyLayer
AppVersion={#AppVersion}
AppPublisher=The OxyLayer Contributors
AppPublisherURL={#Repository}
AppSupportURL={#Repository}/issues
AppUpdatesURL={#Repository}/releases
VersionInfoVersion={#WinVersion}.0
VersionInfoProductName=OxyLayer
DefaultDirName={autopf}\OxyLayer
DisableDirPage=no
DefaultGroupName=OxyLayer
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile={#RepoRoot}\packaging\icons\oxylayer.ico
UninstallDisplayIcon={app}\oxylayer.ico
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir={#RepoRoot}\dist
OutputBaseFilename=OxyLayer-{#AppVersion}-windows-x86_64-setup

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\oxylayer-app.exe"; DestDir: "{app}"; DestName: "OxyLayer.exe"; Flags: ignoreversion
Source: "{#RepoRoot}\packaging\icons\oxylayer.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE-MIT"; DestDir: "{app}"; DestName: "LICENSE-MIT.txt"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE-APACHE"; DestDir: "{app}"; DestName: "LICENSE-APACHE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\OxyLayer"; Filename: "{app}\OxyLayer.exe"; IconFilename: "{app}\oxylayer.ico"; WorkingDir: "{app}"
Name: "{autodesktop}\OxyLayer"; Filename: "{app}\OxyLayer.exe"; IconFilename: "{app}\oxylayer.ico"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\OxyLayer.exe"; Description: "{cm:LaunchProgram,OxyLayer}"; Flags: nowait postinstall skipifsilent
