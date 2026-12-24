; Pare-feu : le meme nom que dans firewall.rs.
!define FW_RULE 'name="SkyDrop - $INSTDIR"'

; Autorise SkyDrop aupres des appareils du meme reseau, jamais d'Internet.
; Tous les profils : Windows 11 classe d'office un nouveau Wi-Fi en "public".
; Un seul accord administrateur, demande une seule fois. Refuse, SkyDrop
; s'installe quand meme et Windows posera sa question au premier lancement.
!macro SKYDROP_FIREWALL
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall show rule ${FW_RULE}'
  Pop $0
  ${If} $0 <> 0
    UserInfo::GetAccountType
    Pop $1
    StrCpy $2 1
    ${If} ${Silent}
    ${OrIf} $PassiveMode = 1
      ; Personne devant l'ecran : on ne demande rien.
      ${If} $1 != "Admin"
        StrCpy $2 0
      ${EndIf}
    ${Else}
      ${If} $LANGUAGE = 1036
        StrCpy $3 "Derni${U+00E8}re ${U+00E9}tape : autorise SkyDrop dans le pare-feu.$\n$\nTes autres appareils pourront ainsi trouver ce PC, uniquement sur ton r${U+00E9}seau local. Windows va te demander de confirmer."
      ${Else}
        StrCpy $3 "One last step: allow SkyDrop through the firewall.$\n$\nThis lets your other devices find this PC, on your local network only. Windows will ask you to confirm."
      ${EndIf}
      MessageBox MB_OKCANCEL|MB_ICONINFORMATION "$3" IDOK +2
      StrCpy $2 0
    ${EndIf}
    ${If} $2 = 1
      ; SkyDrop s'autorise lui-meme (firewall.rs) : Windows affiche son nom.
      ExecShellWait "runas" "$INSTDIR\${MAINBINARYNAME}.exe" "--allow-network"
      ClearErrors
    ${EndIf}
  ${EndIf}
!macroend

; Windows garde en memoire le nom des raccourcis et les anciennes icones.
!macro NSIS_HOOK_PREINSTALL
  Rename "$SMPROGRAMS\Skydrop.lnk" "$SMPROGRAMS\SkyDrop.lnk"
  Rename "$DESKTOP\Skydrop.lnk" "$DESKTOP\SkyDrop.lnk"
  ClearErrors
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; SHCNE_ASSOCCHANGED : l'explorateur relit toutes les icones.
  System::Call "shell32::SHChangeNotify(i 0x08000000, i 0x1000, p 0, p 0)"
  nsExec::Exec '"$SYSDIR\ie4uinit.exe" -show'
  Pop $0
  !insertmacro SKYDROP_FIREWALL
!macroend

; Avant d'effacer SkyDrop, qui retire lui-meme son autorisation.
!macro NSIS_HOOK_PREUNINSTALL
  ; Lance par une mise a jour, le desinstalleur tourne depuis le dossier de
  ; SkyDrop : l'autorisation reste, pour ne pas la redemander.
  ${If} $EXEDIR != $INSTDIR
  ${AndIf} $UpdateMode <> 1
    nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall show rule ${FW_RULE}'
    Pop $0
    UserInfo::GetAccountType
    Pop $1
    ${If} ${Silent}
    ${AndIf} $1 != "Admin"
      StrCpy $0 1
    ${EndIf}
    ${If} $0 = 0
      ExecShellWait "runas" "$INSTDIR\${MAINBINARYNAME}.exe" "--forget-network"
      ClearErrors
    ${EndIf}
  ${EndIf}
!macroend
