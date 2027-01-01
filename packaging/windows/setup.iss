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
AppSupportURL=https://github.com/lejylabs/shotlet/issues
AppUpdatesURL=https://github.com/lejylabs/shotlet/releases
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
; Tells running programs about the new PATH, so that a newly opened terminal finds shotlet.
ChangesEnvironment=yes
SetupIconFile=shotlet.ico
; Light or dark like Windows. The images fit both; without the second line of each, dark mode shows those of Inno Setup.
WizardStyle=modern dynamic
WizardImageFile=setup-wizard-large-100.bmp,setup-wizard-large-200.bmp
WizardImageFileDynamicDark=setup-wizard-large-100.bmp,setup-wizard-large-200.bmp
WizardSmallImageFile=..\linux\hicolor\64.png,..\linux\hicolor\128.png
WizardSmallImageFileDynamicDark=..\linux\hicolor\64.png,..\linux\hicolor\128.png
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename=shotlet-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"

[CustomMessages]
en.AddToPath=Add to PATH, to use "shotlet" in a terminal
de.AddToPath=In PATH aufnehmen (Befehl "shotlet" im Terminal)
es.AddToPath=Añadir a PATH para usar "shotlet" en una terminal
fr.AddToPath=Ajouter à PATH pour utiliser "shotlet" dans un terminal
pt.AddToPath=Adicionar ao PATH para usar "shotlet" no terminal
ru.AddToPath=Добавить в PATH, чтобы использовать "shotlet" в терминале
ja.AddToPath=PATH に追加して、ターミナルで "shotlet" を使えるようにする
ko.AddToPath=터미널에서 "shotlet"을 쓸 수 있도록 PATH에 추가

[Tasks]
Name: "addtopath"; Description: "{cm:AddToPath}"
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

; These commands remove only entries that belong to this copy. Settings, history and images stay.
[UninstallRun]
Filename: "{app}\shotlet.exe"; Parameters: "autostart disable"; Flags: runhidden; RunOnceId: "autostart"
Filename: "{app}\shotlet.exe"; Parameters: "desktop associations disable"; Flags: runhidden; RunOnceId: "associations"
Filename: "{app}\shotlet.exe"; Parameters: "desktop upload-menu disable"; Flags: runhidden; RunOnceId: "uploadmenu"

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

// False if PATH cannot be read as text; it must not be written then.
function ReadPath(var Path: String): Boolean;
begin
  Path := '';
  Result := RegQueryStringValue(HKCU, 'Environment', 'Path', Path) or not RegValueExists(HKCU, 'Environment', 'Path');
end;

procedure AddToPath(Folder: String);
var
  Path: String;
begin
  if not ReadPath(Path) or (Pos(';' + Lowercase(Folder) + ';', ';' + Lowercase(Path) + ';') > 0)
    or (Pos(';' + Lowercase(Folder) + '\;', ';' + Lowercase(Path) + ';') > 0) then
    exit;
  if (Path <> '') and (Path[Length(Path)] <> ';') then
    Path := Path + ';';
  if not RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Path + Folder) then
    Log('PATH could not be changed');
end;

procedure RemoveFromPath(Folder: String);
var
  Path: String;
  At: Integer;
begin
  if not ReadPath(Path) then
    exit;
  At := Pos(';' + Lowercase(Folder) + ';', ';' + Lowercase(Path) + ';');
  if At = 0 then
    exit;
  Delete(Path, At, Length(Folder) + 1);
  // The last entry leaves the separator in front of it.
  if (At > 1) and (At > Length(Path)) then
    Delete(Path, At - 1, 1);
  if not RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Path) then
    Log('PATH could not be changed');
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usPostUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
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
    if WizardIsTaskSelected('addtopath') then
      AddToPath(ExpandConstant('{app}'));
    if HadAutostart then
      RunHidden(ExpandConstant('{app}\shotlet.exe'), 'autostart enable');
    if HadAssociations then
      RunHidden(ExpandConstant('{app}\shotlet.exe'), 'desktop associations enable');
  end;
end;
