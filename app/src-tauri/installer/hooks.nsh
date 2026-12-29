; Takes the mods out of the game before HorizonMods is removed, so the game does not stay changed with nothing left to
; change it back. Not for an update. `hz-app.exe --reset-to-stock` ends with 0 when the game is as it was.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    hz_again:
    ClearErrors
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --reset-to-stock' $0
    ${If} ${Errors}
      StrCpy $0 1
    ${EndIf}
    ${If} $0 <> 0
      ${If} $LANGUAGE = 1045
        MessageBox MB_ABORTRETRYIGNORE|MB_ICONEXCLAMATION "Nie wszystkie pliki modów udało się usunąć z gry.$\n$\nPrzerwij: HorizonMods zostaje. Uruchom go i użyj Reset to stock na ekranie Home, zobaczysz tam powód.$\nPonów: zamknij najpierw grę.$\nZignoruj: usuń HorizonMods, a pliki modów zostaną w grze." /SD IDIGNORE IDRETRY hz_again IDIGNORE hz_go_on
      ${Else}
        MessageBox MB_ABORTRETRYIGNORE|MB_ICONEXCLAMATION "Some mod files could not be taken out of the game.$\n$\nAbort: keep HorizonMods. Start it and use Reset to stock on Home, which says why.$\nRetry: close the game first.$\nIgnore: remove HorizonMods and leave the mod files in the game." /SD IDIGNORE IDRETRY hz_again IDIGNORE hz_go_on
      ${EndIf}
      Abort
    ${EndIf}
    hz_go_on:
  ${EndIf}
!macroend
