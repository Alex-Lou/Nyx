; Installateur Windows de Nyx (Inno Setup 6).
;
; • Installation pour l'utilisateur seul, sans droits administrateur :
;   %LOCALAPPDATA%\Programs\Nyx — dossier modifiable, donc les mises à jour
;   intégrées (latest.json signé) remplacent Nyx.exe en silence.
; • Menu Démarrer, raccourci Bureau (case cochée), entrée dans
;   « Applications installées » pour désinstaller proprement.
; • Les données (coffre, favoris, réglages : %LOCALAPPDATA%\Nyx) ne sont
;   jamais touchées, ni à l'installation ni à la désinstallation.
;
; Compilé par la CI : iscc /DNyxVersion=X.Y.Z /DSourceExe=…\Nyx.exe nyx.iss

#ifndef NyxVersion
  #define NyxVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\..\dist\Nyx.exe"
#endif

[Setup]
AppId={{6F3E1C2A-8B4D-4E5F-9A7B-1C2D3E4F5A6B}
AppName=Nyx
AppVersion={#NyxVersion}
AppVerName=Nyx {#NyxVersion}
AppPublisher=Cybwu
VersionInfoVersion={#NyxVersion}
VersionInfoProductName=Nyx
DefaultDirName={localappdata}\Programs\Nyx
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableWelcomePage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\..\dist
OutputBaseFilename=Nyx-Setup
SetupIconFile=..\..\assets\icons\nyx.ico
UninstallDisplayIcon={app}\Nyx.exe
UninstallDisplayName=Nyx
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=force
RestartApplications=no
ShowLanguageDialog=no

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "Créer un raccourci sur le Bureau"; GroupDescription: "Raccourcis :"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "Nyx.exe"; Flags: ignoreversion

[InstallDelete]
; Restes d'une mise à jour intégrée interrompue.
Type: files; Name: "{app}\Nyx.old.exe"
Type: files; Name: "{app}\Nyx.new.exe"

[Icons]
Name: "{userprograms}\Nyx"; Filename: "{app}\Nyx.exe"
Name: "{userdesktop}\Nyx"; Filename: "{app}\Nyx.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Nyx.exe"; Description: "Lancer Nyx"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\Nyx.old.exe"
Type: files; Name: "{app}\Nyx.new.exe"
