@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "BASH_EXE=%ProgramFiles%\Git\bin\bash.exe"
if not exist "%BASH_EXE%" set "BASH_EXE=%LocalAppData%\Programs\Git\bin\bash.exe"
if not exist "%BASH_EXE%" (
  echo Install Git for Windows or run bash script/build-windows-native from Git Bash.
  exit /b 1
)
"%BASH_EXE%"  -c "bash script/build-windows-native"
if errorlevel 1 (
  echo Build failed. Review the error above.
  pause
  exit /b 1
)
explorer.exe /select,"%CD%\dist\noah-windows-x86_64.exe"
