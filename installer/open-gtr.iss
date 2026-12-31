; Per user, no administrator rights. Keep AppId unchanged so that a newer version replaces the old one.
#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
[Setup]
AppId={{7C1B9E52-4A53-4F0E-9B7A-0D2C5E9A6B11}
AppName=open-gtr
AppVersion={#MyAppVersion}
AppPublisher=aon-co-jp
AppPublisherURL=https://open-gtr.com/
DefaultDirName={autopf}\open-gtr
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
Compression=lzma2
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=open-gtr-setup-windows-x64
[Languages]
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"
[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
[Files]
Source: "..\target\release\gtr.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
; open-sandbox (needs Python 3.10+)
Source: "..\sandbox\*"; DestDir: "{app}\sandbox"; Excludes: "__pycache__,tests"; Flags: ignoreversion recursesubdirs
[Icons]
; gtr makes "models" in its working folder, so it starts in the user's documents.
Name: "{autoprograms}\open-gtr"; Filename: "{app}\gtr.exe"; WorkingDir: "{userdocs}"
Name: "{autodesktop}\open-gtr"; Filename: "{app}\gtr.exe"; WorkingDir: "{userdocs}"; Tasks: desktopicon
[Run]
Filename: "{app}\gtr.exe"; WorkingDir: "{userdocs}"; Description: "open-gtr"; Flags: postinstall nowait skipifsilent
