[Setup]
AppId={{8F3A2C41-6B7D-4E9A-A1C2-5A6B7C8D9E01}
AppName=RustServ
AppVersion=1.1
AppPublisher=FAST3R021
AppPublisherURL=https://github.com/FAST3R021
AppSupportURL=https://github.com/FAST3R021/RustServ
DefaultDirName={autopf}\RustServ
DefaultGroupName=RustServ
DisableProgramGroupPage=yes
OutputDir=installer
OutputBaseFilename=RustServ-Setup
SetupIconFile=assets\rustserv.ico
Compression=lzma
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\rustserv.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "target\release\rustserv.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\RustServ"; Filename: "{app}\rustserv.exe"
Name: "{autodesktop}\RustServ"; Filename: "{app}\rustserv.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rustserv.exe"; Description: "{cm:LaunchProgram,RustServ}"; Flags: nowait postinstall skipifsilent
