#define MyAppName "Umay Dock"
#define MyAppVersion "0.2.46"
#define MyAppExeName "Umay-Dock.exe"

[Setup]
AppId={{749783A4-725F-4DB0-9EC7-3961FF95E3AA}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher=Umay
AppPublisherURL=https://github.com/uurcanfdn1/umay-dock
AppSupportURL=https://github.com/uurcanfdn1/umay-dock/issues
DefaultDirName={localappdata}\Programs\Umay\Dock
DefaultGroupName=Umay Dock
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UsePreviousAppDir=yes
DisableDirPage=yes
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
OutputDir=..\dist
OutputBaseFilename=Umay-Dock-v0.2.46-Setup
SetupIconFile=..\assets\kenar.ico
UninstallDisplayName=Umay Dock
UninstallDisplayIcon={app}\{#MyAppExeName}
CloseApplications=yes
RestartApplications=no
SetupLogging=yes

[Files]
Source: "..\target\release\umay-dock.exe"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion
Source: "..\target\release\kenar_tray_observer.dll"; DestDir: "{app}"; Flags: ignoreversion

[Tasks]
Name: "desktopicon"; Description: "Masaüstü kısayolu oluştur"; GroupDescription: "Ek görevler:"

[Icons]
Name: "{autoprograms}\Umay Dock"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{autodesktop}\Umay Dock"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Umay Dock'u aç"; Flags: nowait postinstall skipifsilent
