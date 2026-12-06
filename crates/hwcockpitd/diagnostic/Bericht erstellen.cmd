@echo off
rem SPDX-License-Identifier: MPL-2.0
rem
rem HardwareCockpit - hardware report (docs\07-operations\support.md, "Hardware report").
rem
rem Starts hwcockpitd.exe --diagnose beside this file with administrator rights.
rem The elevation is asked for hwcockpitd.exe itself, so that Windows' prompt
rem names the signed program and its publisher - not this script, which
rem cannot carry a signature, and not the command processor. The report is
rem written beside hwcockpitd.exe (report_place in crates\hwcockpitd\src\diagnose.rs).
rem
rem Kept in the repository and copied into the bundle by
rem scripts\build-diagnostic.ps1.
rem CRLF line endings and UTF-8 without a BOM (.gitattributes): a BOM would
rem spoil the first line, and the messages are read after chcp 65001.
setlocal
chcp 65001 >nul
set "HWCOCKPIT_HERE=%~dp0"
if not exist "%HWCOCKPIT_HERE%hwcockpitd.exe" (
    echo hwcockpitd.exe liegt nicht neben dieser Datei - das Paket ist unvollständig.
    echo hwcockpitd.exe is not beside this file - the bundle is incomplete.
    echo.
    pause
    exit /b 1
)
echo Windows fragt gleich nach Administratorrechten für hwcockpitd.exe.
echo Windows will now ask for administrator rights for hwcockpitd.exe.
echo.
powershell.exe -NoProfile -NonInteractive -Command "try { $run = Start-Process -FilePath (Join-Path $env:HWCOCKPIT_HERE 'hwcockpitd.exe') -ArgumentList '--diagnose' -WorkingDirectory $env:HWCOCKPIT_HERE -Verb RunAs -Wait -PassThru; exit $run.ExitCode } catch { exit 1223 }"
set "HWCOCKPIT_CODE=%errorlevel%"
if "%HWCOCKPIT_CODE%"=="1223" goto declined
if not "%HWCOCKPIT_CODE%"=="0" goto failed
echo Fertig. Der Bericht liegt neben dieser Datei:
echo Done. The report lies beside this file:
dir /b /o-d "%HWCOCKPIT_HERE%hwcockpit-report-*.txt"
echo.
echo Bitte vor dem Weitergeben durchlesen - der Bericht nennt den Rechner nicht.
echo Please read it before passing it on - the report does not name the computer.
goto end

:declined
echo hwcockpitd.exe wurde nicht gestartet - meist, weil die Frage nach
echo Administratorrechten abgelehnt wurde. Ohne sie entsteht kein Bericht.
echo hwcockpitd.exe was not started - usually because the question for
echo administrator rights was declined. Without them there is no report.
goto end

:failed
echo Der Lauf endete mit dem Code %HWCOCKPIT_CODE%; ein Bericht entstand nicht.
echo Was fehlte, steht in LIESMICH.txt unter "Wenn es nicht klappt".
echo The run ended with code %HWCOCKPIT_CODE%; no report was written.
echo What was missing: LIESMICH.txt, "If it does not work".

:end
echo.
pause
