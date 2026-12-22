#ifndef AppVersion
  #define AppVersion "0.6.24"
#endif
#ifndef SourceExe
  #define SourceExe "..\dist\din.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "Din-Setup-v" + AppVersion + "-x64"
#endif

[Setup]
AppId={{B7D5A8E2-4C91-4E6A-9F12-3D8E6A2C1B90}
AppName=Din
AppVersion={#AppVersion}
AppVerName=Din {#AppVersion}
AppPublisher=Din
AppPublisherURL=https://github.com/davidkane0526/Din
AppSupportURL=https://github.com/davidkane0526/Din/issues
AppUpdatesURL=https://github.com/davidkane0526/Din/releases
DefaultDirName={autopf}\Din
DefaultGroupName=Din
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ShowLanguageDialog=auto
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\din.exe
ChangesAssociations=yes
UninstallDisplayName=Din {#AppVersion}
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
CloseApplications=force
CloseApplicationsFilter=din.exe
RestartApplications=no

[Languages]
#ifdef ChineseIsl
Name: "chinesesimplified"; MessagesFile: "{#ChineseIsl}"
#endif
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
#ifdef ChineseIsl
chinesesimplified.AutoStart=开机自动启动 Din
#endif
english.AutoStart=Launch Din automatically at Windows startup

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "{cm:AutoStart}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "din.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Din"; Filename: "{app}\din.exe"
Name: "{autodesktop}\Din"; Filename: "{app}\din.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Din"; ValueData: """{app}\din.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\din.exe"; Description: "{cm:LaunchProgram,Din}"; Flags: nowait postinstall skipifsilent

[Code]
procedure StopRunningDin();
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM din.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningDin();
  Result := '';
end;

procedure RemoveAdminAutostartTask();
var
  ResultCode: Integer;
begin
  { 管理员开机自启动的计划任务在卸载时一并删除；删除最高权限任务可能需要
    管理员权限，失败时静默跳过（任务指向已卸载的 exe 不会再拉起任何程序，
    也可在任务计划程序中手动删除 DinAdminAutostart）。 }
  Exec(ExpandConstant('{sys}\schtasks.exe'), '/delete /tn DinAdminAutostart /f', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function InitializeUninstall(): Boolean;
begin
  StopRunningDin();
  RemoveAdminAutostartTask();
  Result := True;
end;
