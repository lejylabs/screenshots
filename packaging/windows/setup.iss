; Windows setup for the same single program that is offered as the standalone download.
; Build: ISCC /DVersion=<version> /DProgram=<absolute path of screenshots.exe> /O<folder> setup.iss
; It installs for the current user without administrator rights, into a folder the user can write to,
; so an installed copy updates itself exactly like a standalone one.
#ifndef Version
  #error Pass /DVersion=<version>
#endif
#ifndef Program
  #error Pass /DProgram=<path of screenshots.exe>
#endif

[Setup]
; crates/app-core/src/update.rs keeps the version shown by Windows current under this name.
AppId=lejylabs.screenshots
AppName=Screenshots
AppVersion={#Version}
AppVerName=Screenshots {#Version}
AppPublisher=lejylabs
AppPublisherURL=https://github.com/lejylabs/screenshots
VersionInfoVersion={#Copy(Version, 1, Pos("-", Version + "-") - 1)}
; `cargo xtask update-release` recognizes a setup of the wrong version by this text.
VersionInfoDescription=Screenshots {#Version} Setup
UninstallDisplayName=Screenshots
UninstallDisplayIcon={app}\screenshots.exe
PrivilegesRequired=lowest
DefaultDirName={autopf}\Screenshots
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
; Held by the running app (crates/app-core/src/single_instance.rs). The user is asked to quit it:
; closing it from here could cut off a recording or an upload.
AppMutex=Local\lejylabs.screenshots.running
SetupMutex=Local\lejylabs.screenshots.setup
CloseApplications=no
SetupIconFile=screenshots.ico
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename=screenshots-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "screenshots.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Screenshots"; Filename: "{app}\screenshots.exe"; Parameters: "--show"
Name: "{autodesktop}\Screenshots"; Filename: "{app}\screenshots.exe"; Parameters: "--show"; Tasks: desktopicon

[Run]
Filename: "{app}\screenshots.exe"; Parameters: "--show"; Description: "{cm:LaunchProgram,Screenshots}"; Flags: nowait postinstall skipifsilent

; Both commands remove only entries that belong to this copy. Settings, history and images stay.
[UninstallRun]
Filename: "{app}\screenshots.exe"; Parameters: "autostart disable"; Flags: runhidden; RunOnceId: "autostart"
Filename: "{app}\screenshots.exe"; Parameters: "desktop associations disable"; Flags: runhidden; RunOnceId: "associations"

[UninstallDelete]
Type: files; Name: "{app}\screenshots.previous.exe"
Type: files; Name: "{app}\screenshots.update.exe"
