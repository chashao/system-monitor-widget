; SysWidget NSIS installer hooks.

!macro NSIS_HOOK_PREUNINSTALL
  ; Remove the "Start on login" entries written by tauri-plugin-autostart, so
  ; Windows doesn't try to start a program that no longer exists.
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SysWidget"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "SysWidget"
!macroend
