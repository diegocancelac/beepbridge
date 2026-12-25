; Hooks of the Tauri NSIS installer: the Windows firewall rule (SPEC §15.1).
;
; The installer is per user and never asks for elevation by itself. Adding a firewall rule does
; need it, so that is an optional step with its own question: the rule covers this executable
; only, on private networks only. When it is declined (or in a silent installation), the
; installation goes on and Windows asks the first time BeepBridge listens.
;
; /FIREWALL adds the rule without asking, for unattended installations from an elevated shell.

; The rule is named after the folder, so each user of a PC has their own, and its presence can
; be told from netsh's exit code without reading its translated output.
!define BB_RULE "BeepBridge - $INSTDIR"
!define BB_NETSH '"$SYSDIR\netsh.exe" advfirewall firewall'

; Sets $0 to 0 when the rule of this installation exists.
!macro BB_FIND_RULE
  nsExec::Exec '${BB_NETSH} show rule name="${BB_RULE}"'
  Pop $0
!macroend

; English, or Spanish for the Spanish installer languages.
!macro BB_TEXT VAR ENGLISH SPANISH
  ${If} $LANGUAGE = 1034
  ${OrIf} $LANGUAGE = 3082
    StrCpy ${VAR} "${SPANISH}"
  ${Else}
    StrCpy ${VAR} "${ENGLISH}"
  ${EndIf}
!macroend

; Runs "netsh advfirewall firewall ARGS": as we are, which is enough from an elevated
; installer, and otherwise with a UAC prompt, unless there is nobody to answer it.
!macro BB_NETSH_ELEVATED ARGS
  nsExec::Exec '${BB_NETSH} ${ARGS}'
  Pop $0
  ${If} $0 != 0
  ${AndIfNot} ${Silent}
    ClearErrors
    ExecShellWait "runas" "$SYSDIR\netsh.exe" 'advfirewall firewall ${ARGS}' SW_HIDE
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Push $0
  Push $1

  ; An update in place keeps its rule: nothing to ask.
  !insertmacro BB_FIND_RULE
  ${If} $0 != 0
    StrCpy $1 0
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/FIREWALL" $0
    ${IfNot} ${Errors}
      StrCpy $1 1
    ${ElseIfNot} ${Silent}
    ${AndIf} $PassiveMode <> 1
      !insertmacro BB_TEXT $0 \
        "Allow your phones to reach BeepBridge on private networks?$\n$\nThis adds a Windows Firewall rule for BeepBridge only, and Windows asks for administrator permission. If you say no, Windows asks when you open BeepBridge." \
        "¿Permitir que tus móviles conecten con BeepBridge en redes privadas?$\n$\nSe añade una regla del Firewall de Windows solo para BeepBridge, y Windows pedirá permiso de administrador. Si respondes que no, Windows preguntará al abrir BeepBridge."
      ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION "$0" /SD IDNO IDYES`
        StrCpy $1 1
      ${EndIf}
    ${EndIf}

    ${If} $1 = 1
      !insertmacro BB_NETSH_ELEVATED 'add rule name="${BB_RULE}" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" profile=private enable=yes'
      !insertmacro BB_FIND_RULE
      ${If} $0 != 0
        !insertmacro BB_TEXT $1 \
          "The firewall rule was not added. BeepBridge is installed: Windows will ask when you open it." \
          "La regla del firewall no se ha añadido. BeepBridge está instalado: Windows preguntará al abrirlo."
        DetailPrint "$1"
        ${IfNot} ${Silent}
          MessageBox MB_OK|MB_ICONINFORMATION "$1" /SD IDOK
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}

  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Push $0
  Push $1

  ${If} $UpdateMode <> 1
    !insertmacro BB_FIND_RULE
    ${If} $0 = 0
      !insertmacro BB_TEXT $1 \
        "BeepBridge now removes its firewall rule. Windows asks for administrator permission." \
        "BeepBridge va a quitar su regla del firewall. Windows pedirá permiso de administrador."
      ${IfNot} ${Silent}
        MessageBox MB_OK|MB_ICONINFORMATION "$1" /SD IDOK
      ${EndIf}
      !insertmacro BB_NETSH_ELEVATED 'delete rule name="${BB_RULE}"'
      !insertmacro BB_FIND_RULE
      ${If} $0 = 0
        !insertmacro BB_TEXT $1 \
          "The firewall rule is still there. You can delete it in Windows Defender Firewall, under Inbound Rules:$\n${BB_RULE}" \
          "La regla del firewall sigue ahí. Puedes borrarla en Firewall de Windows Defender, en Reglas de entrada:$\n${BB_RULE}"
        DetailPrint "$1"
        ${IfNot} ${Silent}
          MessageBox MB_OK|MB_ICONEXCLAMATION "$1" /SD IDOK
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; The uninstaller's "delete the application data" box, unticked unless the user ticks it,
  ; only covers the window's WebView data. Ticked, it means the settings too: identity, paired
  ; phones, profiles and ledger. The CSV scan log in Documents is never touched.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RMDir /r "$APPDATA\BeepBridge"
  ${EndIf}

  Pop $1
  Pop $0
!macroend
