; Closes HorizonMods before its program file is replaced or removed. Tauri's own check ends every program that has the file open,
; also one that only reads it: a browser sending it somewhere, a backup. This one ends HorizonMods and spares the others.
; Included from the hooks, where Tauri's macro of the same name exists already; its sections then use this one.
!macroundef CheckIfAppIsRunning
!macro CheckIfAppIsRunning executablePath productName
  !define UniqueID ${__LINE__}
  nsis_tauri_utils::StrReplace "$(appRunning)" "{{product_name}}" "${productName}"
  Pop $AppRunningMessage
  nsis_tauri_utils::StrReplace "$(appRunningOkKill)" "{{product_name}}" "${productName}"
  Pop $AppRunningPrompt
  nsis_tauri_utils::StrReplace "$(failedToKillApp)" "{{product_name}}" "${productName}"
  Pop $FailedToKillAppMessage

  !insertmacro RestartManager_StartSession $RestartManagerSession
  ${If} $RestartManagerSession != ""
    StrCpy $5 0 ; how many of them are HorizonMods
    !insertmacro RestartManager_RegisterFile $RestartManagerSession "${executablePath}"
    System::Call 'RSTRTMGR::RmGetList(i $RestartManagerSession, *i .r1, *i 0, p 0, *i .r3) i .r0'
    ${If} $0 = ${ERROR_MORE_DATA}
      ; RM_PROCESS_INFO, 668 bytes each: the process id and the time it started (12 bytes), names and states
      IntOp $4 $1 + 8 ; one may have been started since
      IntOp $0 $4 * 668
      System::Alloc $0
      Pop $2
      System::Call 'RSTRTMGR::RmGetList(i $RestartManagerSession, *i .r1, *i r4r4, p r2, *i .r3) i .r0'
      ${If} $0 <> 0
        StrCpy $4 0
      ${EndIf}
      ${While} $4 > 0
        IntOp $4 $4 - 1
        IntOp $0 $4 * 668
        IntPtrOp $6 $2 + $0
        System::Call '*$6(i .r7)'
        System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r7) p .r7' ; PROCESS_QUERY_LIMITED_INFORMATION
        StrCpy $8 "${MAINBINARYNAME}.exe" ; one that can't be asked is taken for HorizonMods, as it was before
        ${If} $7 P<> 0
          System::Call 'kernel32::QueryFullProcessImageNameW(p r7, i 0, w .r8, *i ${NSIS_MAX_STRLEN})'
          System::Call 'kernel32::CloseHandle(p r7)'
          ${GetFileName} $8 $8
        ${EndIf}
        ${If} $8 == "${MAINBINARYNAME}.exe"
          IntOp $5 $5 + 1
        ${Else}
          System::Call 'RSTRTMGR::RmAddFilter(i $RestartManagerSession, p 0, p r6, p 0, i 2)' ; RmNoShutdown
        ${EndIf}
      ${EndWhile}
      System::Free $2
    ${EndIf}
    ${If} $5 > 0
      ; HorizonMods runs as an administrator or for another account
      IntOp $0 $3 & ${RmRebootReasonPermissionDenied}
      ${If} $0 <> 0
        nsis_tauri_utils::StrReplace "$(noPermissionToCloseApp)" "{{product_name}}" "${productName}"
        Pop $AppRunningMessage
        StrCpy $FailedToKillAppMessage $AppRunningMessage
        Goto kill_failed_${UniqueID}
      ${EndIf}
      IfSilent kill_${UniqueID} 0
      ${IfThen} $PassiveMode != 1 ${|} MessageBox MB_OKCANCEL $AppRunningPrompt IDOK kill_${UniqueID} IDCANCEL cancel_${UniqueID} ${|}
      kill_${UniqueID}:
      System::Call 'RSTRTMGR::RmShutdown(i $RestartManagerSession, i ${RmForceShutdown}, p 0) i .r0'
      ${If} $0 <> 0
        kill_failed_${UniqueID}:
        !insertmacro RestartManager_EndSession $RestartManagerSession
        IfSilent 0 ui_${UniqueID}
        !insertmacro WriteErrorToConsole "$AppRunningMessage$\n"
        Abort
        ui_${UniqueID}:
        Abort $FailedToKillAppMessage
        cancel_${UniqueID}:
        !insertmacro RestartManager_EndSession $RestartManagerSession
        Abort $AppRunningMessage
      ${EndIf}
    ${EndIf}
    !insertmacro RestartManager_EndSession $RestartManagerSession
  ${EndIf}
  !undef UniqueID
!macroend
