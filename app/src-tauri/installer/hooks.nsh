; Takes the mods out of the game before HorizonMods is removed, so the game does not stay changed with nothing left to
; change it back. Not for an update. `hz-app.exe --reset-to-stock` ends with 0 when the game is as it was.
!macro NSIS_HOOK_PREUNINSTALL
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
        MessageBox MB_ABORTRETRYIGNORE|MB_ICONEXCLAMATION "Nie wszystkie pliki modów udało się usunąć z gry.$\n$\nPrzerwij: HorizonMods zostaje. Uruchom go i użyj Reset to stock na ekranie Home, zobaczysz tam powód.$\nPonów: zamknij najpierw grę.$\nZignoruj: usuń HorizonMods, a pliki modów zostaną w grze. Dane aplikacji też zostaną: z nimi HorizonMods może później przywrócić grę." /SD IDIGNORE IDRETRY hz_again IDIGNORE hz_go_on
      ${Else}
        MessageBox MB_ABORTRETRYIGNORE|MB_ICONEXCLAMATION "Some mod files could not be taken out of the game.$\n$\nAbort: keep HorizonMods. Start it and use Reset to stock on Home, which says why.$\nRetry: close the game first.$\nIgnore: remove HorizonMods and leave the mod files in the game. The app data stays too: with it HorizonMods can put the game back later." /SD IDIGNORE IDRETRY hz_again IDIGNORE hz_go_on
      ${EndIf}
      Abort
    ${EndIf}
    hz_go_on:
    ; The app data says which files are the mods' and which are the game's own. Without it nothing could ever put the game back.
    ${If} $0 <> 0
      StrCpy $DeleteAppDataCheckboxState 0
    ${EndIf}
  ${EndIf}
  ; Without the program (an antivirus may have taken it) nothing can take the mods out now: their record has to stay.
  ${If} $UpdateMode <> 1
  ${AndIfNot} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $0 0
    ${If} ${FileExists} "$APPDATA\app.horizonmods.launcher\state\ledger.jsonl"
      StrCpy $0 1
    ${EndIf}
    ; the second and later game folders
    FindFirst $1 $2 "$APPDATA\app.horizonmods.launcher\state\games\*"
    ${DoWhile} $2 != ""
      ${If} ${FileExists} "$APPDATA\app.horizonmods.launcher\state\games\$2\ledger.jsonl"
        StrCpy $0 1
      ${EndIf}
      FindNext $1 $2
    ${Loop}
    FindClose $1
    ${If} $0 = 1
      ${If} $LANGUAGE = 1045
        MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "W grze wciąż są pliki modów, a pliku programu HorizonMods już nie ma (mógł go usunąć antywirus), więc teraz nie da się ich wyjąć.$\n$\nAnuluj: nic nie zostanie usunięte. Zainstaluj HorizonMods ponownie, a potem go usuń: mody zostaną wyjęte z gry.$\nOK: usuń HorizonMods, a pliki modów zostaną w grze. Dane aplikacji też zostaną: z nimi HorizonMods może później przywrócić grę." /SD IDOK IDOK hz_without_program
      ${Else}
        MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "There are still mod files in the game, and the program file of HorizonMods is gone (an antivirus may have taken it), so they can't be taken out now.$\n$\nCancel: nothing is removed. Install HorizonMods again and then remove it: that takes the mods out of the game.$\nOK: remove HorizonMods and leave the mod files in the game. The app data stays too: with it HorizonMods can put the game back later." /SD IDOK IDOK hz_without_program
      ${EndIf}
      Abort
      hz_without_program:
      StrCpy $DeleteAppDataCheckboxState 0
    ${EndIf}
  ${EndIf}
!macroend
