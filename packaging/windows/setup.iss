; Windows setup for the same single program that is offered as the standalone download.
; Build: ISCC /DVersion=<version> /DProgram=<absolute path of shotlet.exe> /O<folder> setup.iss
; It installs for the current user without administrator rights, into a folder the user can write to,
; so an installed copy updates itself exactly like a standalone one.
#ifndef Version
  #error Pass /DVersion=<version>
#endif
#ifndef Program
  #error Pass /DProgram=<path of shotlet.exe>
#endif

[Setup]
; crates/app-core/src/update.rs keeps the version shown by Windows current under this name.
; Still the name from before the app was called Shotlet, so that Windows replaces such a copy.
AppId=lejylabs.screenshots
AppName=Shotlet
AppVersion={#Version}
AppVerName=Shotlet {#Version}
AppPublisher=lejylabs
AppPublisherURL=https://shotlet.net
VersionInfoVersion={#Copy(Version, 1, Pos("-", Version + "-") - 1)}
; `cargo xtask update-release` recognizes a setup of the wrong version by this text.
VersionInfoDescription=Shotlet {#Version} Setup
UninstallDisplayName=Shotlet
UninstallDisplayIcon={app}\shotlet.exe
PrivilegesRequired=lowest
DefaultDirName={autopf}\Shotlet
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
; Held by the running app (crates/app-core/src/single_instance.rs). The user is asked to quit it:
; closing it from here could cut off a recording or an upload.
AppMutex=Local\lejylabs.screenshots.running
SetupMutex=Local\lejylabs.screenshots.setup
CloseApplications=no
SetupIconFile=shotlet.ico
WizardStyle=modern
WizardImageFile=setup-wizard-large-100.bmp,setup-wizard-large-200.bmp
WizardSmallImageFile=setup-wizard-small-100.bmp,setup-wizard-small-150.bmp,setup-wizard-small-200.bmp
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename=shotlet-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "shotlet.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

; What a copy from before the app was called Shotlet has under its old name.
[InstallDelete]
Type: files; Name: "{app}\screenshots.exe"
Type: files; Name: "{app}\screenshots.previous.exe"
Type: files; Name: "{app}\screenshots.update.exe"
Type: files; Name: "{autoprograms}\Screenshots.lnk"
Type: files; Name: "{autodesktop}\Screenshots.lnk"

[Icons]
Name: "{autoprograms}\Shotlet"; Filename: "{app}\shotlet.exe"; Parameters: "--show"
Name: "{autodesktop}\Shotlet"; Filename: "{app}\shotlet.exe"; Parameters: "--show"; Tasks: desktopicon

[Run]
Filename: "{app}\shotlet.exe"; Parameters: "--show"; Description: "{cm:LaunchProgram,Shotlet}"; Flags: nowait postinstall skipifsilent

; Both commands remove only entries that belong to this copy. Settings, history and images stay.
[UninstallRun]
Filename: "{app}\shotlet.exe"; Parameters: "autostart disable"; Flags: runhidden; RunOnceId: "autostart"
Filename: "{app}\shotlet.exe"; Parameters: "desktop associations disable"; Flags: runhidden; RunOnceId: "associations"

[UninstallDelete]
Type: files; Name: "{app}\shotlet.previous.exe"
Type: files; Name: "{app}\shotlet.update.exe"

[Code]
// The old program removes its login and "Open with" entries, the new one adds them again.
var
  HadAutostart, HadAssociations: Boolean;

function Starts(Key, Name, Path: String): Boolean;
var
  Command: String;
begin
  Result := RegQueryStringValue(HKCU, Key, Name, Command) and (Pos(Lowercase(Path), Lowercase(Command)) > 0);
end;

procedure RunHidden(Path, Arguments: String);
var
  Code: Integer;
begin
  if not Exec(Path, Arguments, '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    Log(Path + ' ' + Arguments + ' did not succeed');
end;

procedure CurStepChanged(Step: TSetupStep);
var
  Old, RunKey: String;
begin
  if Step = ssInstall then begin
    Old := ExpandConstant('{app}\screenshots.exe');
    if not FileExists(Old) then
      exit;
    RunKey := 'Software\Microsoft\Windows\CurrentVersion\Run';
    HadAutostart := Starts(RunKey, 'Screenshots', Old) or Starts(RunKey, 'Shotlet', Old);
    HadAssociations := Starts('Software\Classes\Screenshots.Image\shell\open\command', '', Old)
      or Starts('Software\Classes\Shotlet.Image\shell\open\command', '', Old);
    if HadAutostart then
      RunHidden(Old, 'autostart disable');
    if HadAssociations then
      RunHidden(Old, 'desktop associations disable');
  end else if Step = ssPostInstall then begin
    if HadAutostart then
      RunHidden(ExpandConstant('{app}\shotlet.exe'), 'autostart enable');
    if HadAssociations then
      RunHidden(ExpandConstant('{app}\shotlet.exe'), 'desktop associations enable');
  end;
end;
