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
!macroend
