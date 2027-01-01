; Takes the mods out of the game before HorizonMods is removed, so the game does not stay changed with nothing left to
; change it back. Not for an update. `hz-app.exe --reset-to-stock` ends with 0 when the game is as it was.
!macro NSIS_HOOK_PREUNINSTALL
  !include "${TAURIDIR}\installer\running.nsh"
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ; Another program may hold the file so that it can't be removed: asked before anything changes, not found out at the end.
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ClearErrors
    Rename "$INSTDIR\${MAINBINARYNAME}.exe" "$INSTDIR\${MAINBINARYNAME}.old"
    ${If} ${Errors}
      ${If} $LANGUAGE = 1045
        MessageBox MB_OK|MB_ICONEXCLAMATION "Inny program używa pliku HorizonMods:$\n$INSTDIR\${MAINBINARYNAME}.exe$\n$\nZamknij go i spróbuj jeszcze raz. Nic nie zostało zmienione." /SD IDOK
      ${Else}
        MessageBox MB_OK|MB_ICONEXCLAMATION "Another program is using a file of HorizonMods:$\n$INSTDIR\${MAINBINARYNAME}.exe$\n$\nClose it and try again. Nothing was changed." /SD IDOK
      ${EndIf}
      Abort
    ${EndIf}
    Rename "$INSTDIR\${MAINBINARYNAME}.old" "$INSTDIR\${MAINBINARYNAME}.exe"
  ${EndIf}
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ; The game's own saves are never touched. The copies HorizonMods made go if "Delete app data" was ticked.
    ; a running HorizonMods (also one hidden in the tray) is closed first, so two of them never work on the same files
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ${If} ${FileExists} "$APPDATA\app.horizonmods.launcher\snapshots\*.*"
      ${If} $LANGUAGE = 1045
        MessageBox MB_YESNO|MB_ICONQUESTION "Zapisać Twoje save'y do folderu Dokumenty?$\n$\nSave'y gry zostają na miejscu. Ta kopia obejmuje je oraz wszystkie kopie zrobione przez HorizonMods." /SD IDNO IDNO hz_no_export
      ${Else}
        MessageBox MB_YESNO|MB_ICONQUESTION "Keep a copy of your saves in Documents?$\n$\nThe game's saves stay where they are. This copy holds them and every copy HorizonMods made." /SD IDNO IDNO hz_no_export
      ${EndIf}
      ClearErrors
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --export-saves "$DOCUMENTS"' $0
      ${If} ${Errors}
        StrCpy $0 1
      ${EndIf}
      ${If} $0 <> 0
        ${If} $LANGUAGE = 1045
          MessageBox MB_OK|MB_ICONEXCLAMATION "Nie udało się zapisać kopii. HorizonMods zostaje, nic nie usunięto."
        ${Else}
          MessageBox MB_OK|MB_ICONEXCLAMATION "The copy could not be written. HorizonMods stays and nothing was removed."
        ${EndIf}
        Abort
      ${EndIf}
    ${EndIf}
    hz_no_export:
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

; Nothing is registered before the program is known to fit in its folder: a file that can't be written is passed over without a
; word in a silent run, and what follows would leave shortcuts and links to a program that is not there.
!macro NSIS_HOOK_PREINSTALL
  !include "${TAURIDIR}\installer\running.nsh"
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ClearErrors
  SetOverwrite try
  File "/oname=${MAINBINARYNAME}.new" "${MAINBINARYSRCPATH}"
  SetOverwrite on
  StrCpy $1 1 ; 0: it can't be written. Reading the error flag also clears it.
  ${If} ${Errors}
    StrCpy $1 0
  ${ElseIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    SetFileAttributes "$INSTDIR\${MAINBINARYNAME}.exe" NORMAL
    ClearErrors
    FileOpen $0 "$INSTDIR\${MAINBINARYNAME}.exe" a
    ${If} ${Errors}
      StrCpy $1 0
    ${Else}
      FileClose $0
    ${EndIf}
  ${EndIf}
  Delete "$INSTDIR\${MAINBINARYNAME}.new"
  ${If} $1 = 0
    ${If} $LANGUAGE = 1045
      MessageBox MB_OK|MB_ICONEXCLAMATION "HorizonMods nie może zapisać plików w tym folderze:$\n$INSTDIR$\n$\nWybierz inny folder albo zamknij program, który go używa. Nic nie zostało zainstalowane." /SD IDOK
    ${Else}
      MessageBox MB_OK|MB_ICONEXCLAMATION "HorizonMods can't write its files to this folder:$\n$INSTDIR$\n$\nChoose another folder, or close the program that uses it. Nothing was installed." /SD IDOK
    ${EndIf}
    Abort
  ${EndIf}
!macroend
