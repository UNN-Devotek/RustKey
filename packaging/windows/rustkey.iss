; Inno Setup script. Build with: iscc /DVersion=1.2.3 /DExe=path\to\rustkey.exe rustkey.iss
#ifndef Version
  #error Pass /DVersion=x.y.z
#endif
#ifndef Exe
  #define Exe "..\..\target\release\rustkey.exe"
#endif

[Setup]
AppId={{7B0F6E0B-6C1B-4B7E-9E0B-3B7C7C0F6A52}
AppName=RustKey
AppVersion={#Version}
AppVerName=RustKey {#Version}
AppPublisher=UNN-Devotek
AppPublisherURL=https://github.com/UNN-Devotek/RustKey
AppSupportURL=https://github.com/UNN-Devotek/RustKey/issues
; Installs for the current user, so it needs no administrator prompt.
PrivilegesRequired=lowest
DefaultDirName={autopf}\RustKey
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\..\assets\rustkey.ico
UninstallDisplayIcon={app}\rustkey.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\..\dist
OutputBaseFilename=RustKey-{#Version}-windows-x64-setup

[Tasks]
Name: desktopicon; Description: "Create a &desktop shortcut"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "rustkey.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\..\assets\Inter-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\RustKey"; Filename: "{app}\rustkey.exe"
Name: "{autodesktop}\RustKey"; Filename: "{app}\rustkey.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rustkey.exe"; Description: "Start RustKey"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im rustkey.exe"; Flags: runhidden; RunOnceId: "StopRustKey"
