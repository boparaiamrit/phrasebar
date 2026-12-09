; Phrasebar for Windows: a per-user installer (no admin prompt required) built with Inno Setup 6.
;
;   iscc /DAppVersion=0.1.0 /DOutputName=phrasebar-v0.1.0-windows-x64-setup packaging\windows\phrasebar.iss
;
; Installs phrasebar.exe to %LOCALAPPDATA%\phrasebar\bin, enables Start-at-Windows-Login by default,
; and adds a Start menu shortcut. Uninstalling removes phrasebar.exe, shortcuts, and the startup entry
; while keeping downloaded GGUF models in %LOCALAPPDATA%\phrasebar\models.

#ifndef AppVersion
  #define AppVersion "0.4.0"
#endif
#ifndef OutputName
  #define OutputName "phrasebar-v0.4.0-windows-x64-setup"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\target\release"
#endif

[Setup]
AppId={{7A9E3C54-6D12-4B8E-9C35-2F8A4E1D90B7}
AppName=Phrasebar
AppVersion={#AppVersion}
AppVerName=Phrasebar {#AppVersion}
AppPublisher=Amritpal Singh
AppPublisherURL=https://github.com/boparaiamrit/phrasebar
AppSupportURL=https://github.com/boparaiamrit/phrasebar/issues
AppUpdatesURL=https://github.com/boparaiamrit/phrasebar/releases
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Phrasebar Windows x64 Setup
DefaultDirName={localappdata}\phrasebar\bin
DisableDirPage=yes
DisableProgramGroupPage=yes
UsePreviousTasks=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename={#OutputName}
SetupIconFile=..\..\assets\phrasebar.ico
UninstallDisplayIcon={app}\phrasebar.exe
UninstallDisplayName=Phrasebar
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=force
RestartApplications=no

[Messages]
WelcomeLabel2=This installs Phrasebar {#AppVersion}: type ;; at the end of any sentence in any Windows chat, browser, or editor to highlight and rephrase it in-place using local open GPU models.%n%nPhrasebar buffers zero keystrokes, runs 100% offline on 127.0.0.1, and starts automatically in the system tray when you sign in to Windows. No administrator rights are needed.

[Tasks]
Name: "autostart"; Description: "Start Phrasebar automatically in the system tray when Windows signs in"
Name: "desktopicon"; Description: "Add a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#SourceDir}\phrasebar.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Phrasebar"; Filename: "{app}\phrasebar.exe"; Comment: "Type ;; anywhere to rephrase sentences locally with open GPU models"
Name: "{autodesktop}\Phrasebar"; Filename: "{app}\phrasebar.exe"; Comment: "Type ;; anywhere to rephrase sentences locally with open GPU models"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Phrasebar"; ValueData: """{app}\phrasebar.exe"" --background"; Flags: uninsdeletevalue; Tasks: autostart
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "Phrasebar"; Flags: deletevalue; Tasks: not autostart

[Run]
Filename: "{app}\phrasebar.exe"; Description: "Launch Phrasebar now"; Flags: postinstall nowait skipifsilent
Filename: "{app}\phrasebar.exe"; Parameters: "--background"; Flags: nowait; Check: ShouldRelaunch

[Code]
// Automatic updates run this installer with /VERYSILENT /RELAUNCH=1 so the app comes back in the tray.
function ShouldRelaunch(): Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:RELAUNCH|0}') = '1');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Exec('taskkill.exe', '/F /IM phrasebar.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec('taskkill.exe', '/F /IM llama-server.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(350);
  Result := '';
end;

function InitializeUninstall(): Boolean;
var
  Code: Integer;
begin
  Exec('taskkill.exe', '/F /IM phrasebar.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(250);
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Phrasebar');
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
    MsgBox('Phrasebar has been removed. Downloaded local models and settings remain in ' +
      ExpandConstant('{localappdata}\phrasebar') + '. Delete that folder to remove them too.', mbInformation, MB_OK);
end;
