; Compile with Inno Setup 6. Define PayloadDir explicitly and opt in to the
; redistributable timbre with /DWithJarvis. Never recurse into user data.
#ifndef PayloadDir
  #error Specify /DPayloadDir=... (a clean, staged build)
#endif
#ifndef AppVersion
  #error Specify /DAppVersion=...
#endif

[Setup]
AppId={{AE936C91-C9E8-4486-937C-01E495DC1E85}
AppName=Sky Jarvis
AppVersion={#AppVersion}
AppPublisher=Sky Jarvis
VersionInfoVersion={#AppVersion}.0
DefaultDirName={localappdata}\Programs\Sky Jarvis
DefaultGroupName=Sky Jarvis
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
DisableDirPage=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
OutputDir=..\dist
OutputBaseFilename=Sky-Jarvis-{#AppVersion}-Windows-x64-Setup
SetupIconFile=sky-jarvis.ico
UninstallDisplayIcon={app}\sky-jarvis.ico
Compression=lzma2/normal
SolidCompression=yes
CloseApplications=no
RestartApplications=no

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
#ifdef WithJarvis
Name: "jarvis"; Description: "Incluir o timbre Jarvis em Voz > Jarvis Offline"; GroupDescription: "Voz opcional (o modelo de 2,44 GB pode ser baixado pelo painel)"
#endif
Name: "desktopicon"; Description: "Criar um atalho na área de trabalho"; GroupDescription: "Atalhos"; Flags: unchecked

[Files]
Source: "sky-jarvis.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\Sky Jarvis.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\sky-jarvis-access.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\sky-jarvis-voice.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\sky-qwen.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\onnxruntime.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\onnxruntime_providers_shared.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\sherpa-onnx-c-api.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\sherpa-onnx-cxx-api.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\notices\*.txt"; DestDir: "{app}\notices"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\CONTRIBUTING.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\qwen.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\*.png"; DestDir: "{app}\docs"; Flags: ignoreversion
#ifdef WithJarvis
Source: "{#PayloadDir}\jarvis.sjvoice"; DestDir: "{app}"; Tasks: jarvis; Flags: ignoreversion

[InstallDelete]
Type: files; Name: "{app}\jarvis.sjvoice"; Tasks: not jarvis
#endif

[Icons]
Name: "{group}\Sky Jarvis"; Filename: "{app}\Sky Jarvis.exe"; IconFilename: "{app}\sky-jarvis.ico"
Name: "{userdesktop}\Sky Jarvis"; Filename: "{app}\Sky Jarvis.exe"; IconFilename: "{app}\sky-jarvis.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\Sky Jarvis.exe"; Parameters: "--voice-settings"; Description: "Abrir o Sky Jarvis na aba Voz"; Flags: postinstall nowait skipifsilent
