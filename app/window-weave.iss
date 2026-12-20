#define AppExe "window-weave.exe"
#define ReleaseExe "target\x86_64-pc-windows-msvc\release\" + AppExe
#define AppVersion GetStringFileInfo(AddBackslash(SourcePath) + ReleaseExe, "ProductVersion")

[Setup]
AppId={{AF04BE3B-EB6C-4EC9-978E-EE65E41F96CA}
AppName=Window Weave
AppVersion={#AppVersion}
AppPublisher=Window Weave
DefaultDirName={localappdata}\Programs\Window Weave
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
SetupArchitecture=x64
ArchitecturesAllowed=x64os
MinVersion=10.0.15063
OutputDir=..\dist
OutputBaseFilename=Window-Weave-{#AppVersion}-x64-Setup
SetupIconFile=assets\window-weave.ico
UninstallDisplayIcon={app}\{#AppExe}
VersionInfoVersion={#AppVersion}
VersionInfoProductName=Window Weave
Compression=lzma2
SolidCompression=yes
RestartApplications=no
CloseApplications=yes
CloseApplicationsFilter=window-weave.exe

[Files]
Source: "{#ReleaseExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Window Weave"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; IconFilename: "{app}\{#AppExe}"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Window Weave"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#AppExe}"; Parameters: "--sync-startup"; WorkingDir: "{app}"; Flags: shellexec runasoriginaluser waituntilterminated
Filename: "{app}\{#AppExe}"; Description: "Launch Window Weave"; WorkingDir: "{app}"; Flags: postinstall nowait skipifsilent shellexec runasoriginaluser
