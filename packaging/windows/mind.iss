#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\package"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "mind-v0.1.0-x86_64-windows-setup"
#endif
#ifndef ArchAllowed
  #define ArchAllowed "x64compatible"
#endif
#ifndef ArchInstall64
  #define ArchInstall64 "x64compatible"
#endif

[Setup]
AppId={{8D6B4A7E-5D9F-4C6B-9E2D-1F7A3E5B8C01}
AppName=Mind
AppVersion={#AppVersion}
AppPublisher=SamsterZero
AppPublisherURL=https://github.com/MysteriousZero/Mind
AppSupportURL=https://github.com/MysteriousZero/Mind/issues
AppUpdatesURL=https://github.com/MysteriousZero/Mind/releases
DefaultDirName={autopf}\Mind
DefaultGroupName=Mind
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
Compression=lzma2/normal
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchInstall64}
UninstallDisplayIcon={app}\mind.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Mind"; Filename: "{app}\mind.exe"
Name: "{group}\{cm:UninstallProgram,Mind}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Mind"; Filename: "{app}\mind.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\mind.exe"; Description: "{cm:LaunchProgram,Mind}"; Flags: nowait postinstall skipifsilent
