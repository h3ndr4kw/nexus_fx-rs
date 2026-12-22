; Inno Setup script for NexusFX-rs. Build it through scripts\package.ps1, which
; passes AppVersion, SourceDir (the staged app folder) and OutputDir.
;
; NexusFX-rs installs beside the Dart NexusFX: its own AppId, folder, Start
; menu entry and data folder (%USERPROFILE%\.nexus_fx-rs). Settings, sessions
; and logs live there, so the app folder can be read-only and uninstalling
; leaves the user's data alone.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #error SourceDir is not defined. Run scripts\package.ps1 instead of compiling this file directly.
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

#define AppName "NexusFX-rs"
#define AppExe "nexus-fx-rs.exe"

[Setup]
; Never change AppId: Windows uses it to recognise upgrades of the same app.
; It differs from the Dart NexusFX's, so the two never replace each other.
AppId={{2718AD77-AC72-4941-94B4-FF6A5FBF8BB1}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppName}
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir={#OutputDir}
OutputBaseFilename={#AppName}-{#AppVersion}-setup
SetupIconFile=..\crates\nexus-app\assets\app.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Installs for all users by default; the dialog offers a per-user install
; for people without admin rights.
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
