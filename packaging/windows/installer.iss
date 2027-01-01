#define Version GetEnv("NAVIWAVE_VERSION")
#define Arch GetEnv("NAVIWAVE_ARCH")
#define Binary GetEnv("NAVIWAVE_BINARY")
#if Arch == "aarch64"
  #define Allowed "arm64"
#else
  #define Allowed "x64compatible"
#endif

[Setup]
AppId=dev.edfloreshz.naviwave
AppName=Naviwave
AppVersion={#Version}
AppVerName=Naviwave {#Version}
AppPublisher=Eduardo Flores
AppPublisherURL=https://github.com/edfloreshz/naviwave
DefaultDirName={autopf}\Naviwave
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed={#Allowed}
ArchitecturesInstallIn64BitMode={#Allowed}
MinVersion=10.0.17763
LicenseFile=..\..\LICENSE
SetupIconFile=naviwave.ico
UninstallDisplayIcon={app}\Naviwave.exe
WizardStyle=modern
OutputDir=..\..\target\installer
OutputBaseFilename=Naviwave-{#Version}-{#Arch}-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Binary}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Naviwave"; Filename: "{app}\Naviwave.exe"; AppUserModelID: "dev.edfloreshz.naviwave"
Name: "{autodesktop}\Naviwave"; Filename: "{app}\Naviwave.exe"; AppUserModelID: "dev.edfloreshz.naviwave"; Tasks: desktopicon

[Run]
Filename: "{app}\Naviwave.exe"; Description: "{cm:LaunchProgram,Naviwave}"; Flags: nowait postinstall skipifsilent
