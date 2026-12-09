#define MyAppName "Umay Dock"
#define MyAppVersion "0.2.47"
#define MyAppExeName "Umay-Dock.exe"
#ifndef BuildDir
#define BuildDir "..\target\release"
#endif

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
OutputBaseFilename=Umay-Dock-v0.2.47-Setup
SetupIconFile=..\assets\umay-dock.ico
UninstallDisplayName=Umay Dock
UninstallDisplayIcon={app}\{#MyAppExeName}
CloseApplications=yes
RestartApplications=no
SetupLogging=yes

[Files]
Source: "{#BuildDir}\umay-dock.exe"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion
Source: "{#BuildDir}\umay_tray_observer.dll"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
Type: files; Name: "{app}\kenar_tray_observer.dll"
Type: files; Name: "{app}\kenar_tray_observer-*.dll"

[Tasks]
Name: "desktopicon"; Description: "Masaüstü kısayolu oluştur"; GroupDescription: "Ek görevler:"

[Icons]
Name: "{autoprograms}\Umay Dock"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{autodesktop}\Umay Dock"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Umay Dock'u aç"; Flags: nowait postinstall skipifsilent
