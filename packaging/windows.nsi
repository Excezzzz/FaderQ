Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define APPDIR "$LOCALAPPDATA\Programs\FaderQ"
!define LINK "$SMPROGRAMS\FaderQ.lnk"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\FaderQ"
Name "FaderQ"
Caption "FaderQ ${VERSION} Setup"
OutFile "${OUTPUT}"
InstallDir "${APPDIR}"
SetCompressor /SOLID lzma
AllowSkipFiles off
ShowInstDetails show
ShowUninstDetails show

!define MUI_WELCOMEPAGE_TEXT "Install FaderQ ${VERSION} for your Windows account and add a Start menu shortcut.$\r$\n$\r$\nSetup updates an existing installation in place and keeps your settings."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "English"

Var Stage
Var Previous
Var Lock
Var UpdatePID
Var UpdateArgs

!macro Initialize
    SetShellVarContext current
    SetRegView 64
    ; Never take a deletion or upgrade path from /D, _?= or the registry.
    StrCpy $INSTDIR "${APPDIR}"
    ReadRegStr $Previous HKCU "${ARP}" "InstallLocation"
!macroend

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "FaderQ requires 64-bit Windows." /SD IDOK
        Abort
    ${EndIf}
    !insertmacro Initialize
    ; Only an explicitly confirmed in-app update may relaunch FaderQ.
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/FADERQUPDATE=" $UpdatePID
    ${IfNot} ${Errors}
    ${AndIf} $UpdatePID != ""
        ${If} $Previous != $INSTDIR
            Abort
        ${EndIf}
        ClearErrors
        ${GetOptions} $R0 "/NOMIDI" $R1
        ${IfNot} ${Errors}
            StrCpy $UpdateArgs "--no-midi"
        ${EndIf}
        ClearErrors
        ; Parent may already have exited. LockApp still checks exclusivity.
        System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i $UpdatePID) p .r0'
        ${If} $0 != 0
            System::Call 'kernel32::WaitForSingleObject(p r0, i 30000) i .r1'
            System::Call 'kernel32::CloseHandle(p r0)'
            ${If} $1 != 0
                Abort
            ${EndIf}
        ${EndIf}
    ${Else}
        StrCpy $UpdatePID ""
    ${EndIf}
    ClearErrors
FunctionEnd

Function .onInstSuccess
    ${If} $UpdatePID != ""
        System::Call 'kernel32::CloseHandle(p $Lock)'
        SetOutPath "$INSTDIR"
        Exec '"$INSTDIR\FaderQ.exe" $UpdateArgs'
    ${EndIf}
FunctionEnd

Function un.onInit
    !insertmacro Initialize
    ${If} $Previous != $INSTDIR
        MessageBox MB_OK|MB_ICONSTOP "No matching FaderQ installation was found for this account." /SD IDOK
        Abort
    ${EndIf}
FunctionEnd

; Hold the same single-instance mutex as src/windows/tray.rs until exit.
!macro LockApp
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\FaderQ.3694b635-24fa-4828-a3ad-e78fcd5e0bb6") p .r0 ?e'
    Pop $1
    StrCpy $Lock $0
    ${If} $Lock == 0
    ${OrIf} $1 == 183
        MessageBox MB_OK|MB_ICONSTOP "Quit FaderQ from the system tray and close any other FaderQ setup window, then try again." /SD IDOK
        Abort
    ${EndIf}
!macroend

!macro EachFile action
    !insertmacro ${action} "FaderQ.exe"
    !insertmacro ${action} "README.md"
    !insertmacro ${action} "LICENSE"
    !insertmacro ${action} "THIRD-PARTY-NOTICES.txt"
    !insertmacro ${action} "Uninstall.exe"
!macroend

!macro CheckFree file
    IfFileExists "$INSTDIR\${file}" conflict
!macroend

!macro ReplaceFile file
    ${If} ${FileExists} "$INSTDIR\${file}"
        Rename "$INSTDIR\${file}" "$Stage\${file}.old"
        IfErrors rollback
    ${EndIf}
    Rename "$Stage\${file}" "$INSTDIR\${file}"
    IfErrors rollback
!macroend

!macro RestoreFile file
    ${IfNot} ${FileExists} "$Stage\${file}"
        Delete "$INSTDIR\${file}"
    ${EndIf}
    ${If} ${FileExists} "$Stage\${file}.old"
        Rename "$Stage\${file}.old" "$INSTDIR\${file}"
    ${EndIf}
!macroend

!macro CleanStage file
    Delete "$Stage\${file}"
!macroend

!macro CleanBackup file
    Delete "$Stage\${file}.old"
!macroend

!macro RemoveFile file
    Delete "$INSTDIR\${file}"
    IfErrors failed
!macroend

Section "FaderQ"
    !insertmacro LockApp
    ${If} $Previous == ""
        !insertmacro EachFile CheckFree
        IfFileExists "${LINK}" conflict
    ${ElseIf} $Previous != $INSTDIR
        Goto conflict
    ${EndIf}

    ; Extract completely before replacing anything. Keep backups on the same volume.
    ClearErrors
    SetOutPath "$INSTDIR"
    IfErrors failed
    GetTempFileName $Stage "$INSTDIR"
    IfErrors failed
    Delete "$Stage"
    CreateDirectory "$Stage"
    IfErrors failed
    SetOutPath "$Stage"
    IfErrors failed
    SetOverwrite on
    File "${PAYLOAD}/FaderQ.exe"
    File "${PAYLOAD}/README.md"
    File "${PAYLOAD}/LICENSE"
    File "${PAYLOAD}/THIRD-PARTY-NOTICES.txt"
    WriteUninstaller "$Stage\Uninstall.exe"
    SetOutPath "$INSTDIR"
    IfErrors cleanup
    !insertmacro EachFile ReplaceFile

    ${IfNot} ${FileExists} "${LINK}"
        CreateShortcut "${LINK}" "$INSTDIR\FaderQ.exe"
        IfErrors rollback
    ${EndIf}
    WriteRegStr HKCU "${ARP}" "DisplayName" "FaderQ"
    WriteRegStr HKCU "${ARP}" "Publisher" "Maltronic"
    WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\FaderQ.exe"
    WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${ARP}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${ARP}" "NoModify" 1
    WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
    IfErrors registration_failed
    !insertmacro EachFile CleanBackup
    RMDir "$Stage"
    Goto done

registration_failed:
    ${If} $Previous == ""
        DeleteRegKey HKCU "${ARP}"
        Delete "${LINK}"
    ${EndIf}
rollback:
    !insertmacro EachFile RestoreFile
cleanup:
    !insertmacro EachFile CleanStage
    RMDir "$Stage"
failed:
    Abort "Installation failed. Check free space and close programs using the installation files."
conflict:
    Abort "Existing files or a shortcut conflict with FaderQ Setup. Move them before installing."
done:
SectionEnd

Section "Uninstall"
    !insertmacro LockApp
    SetOutPath "$TEMP"
    ClearErrors
    !insertmacro EachFile RemoveFile
    Delete "${LINK}"
    IfErrors failed
    DeleteRegKey HKCU "${ARP}"
    IfErrors failed
    RMDir "$INSTDIR"

    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Delete your FaderQ settings too? This also resets settings for portable copies. Choose No to keep them." /SD IDNO IDNO done
    ClearErrors
    Delete "$LOCALAPPDATA\FaderQ\sound.db"
    Delete "$LOCALAPPDATA\FaderQ\sound.db-wal"
    Delete "$LOCALAPPDATA\FaderQ\sound.db-shm"
    Delete "$LOCALAPPDATA\FaderQ\sound.db-journal"
    IfErrors 0 +2
    MessageBox MB_OK|MB_ICONEXCLAMATION "Some settings files could not be removed." /SD IDOK
    RMDir "$LOCALAPPDATA\FaderQ"
    Goto done
failed:
    Abort "Uninstall failed. Close programs using the installation files and retry."
done:
SectionEnd
