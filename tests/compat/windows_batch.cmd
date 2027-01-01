@ECHO OFF
rem SPDX-License-Identifier: MIT
rem Batch files and cmd.exe commands. Ends with 42, or with 1 and a line for each mistake.
if "%~1"=="child" if "%~2"=="two words" exit 7
if "%~1"=="child" exit 8
if "%~1"=="late" set Q=1& set Q=2& if !Q!==2 exit 9
if "%~1"=="late" exit 8
setlocal enabledelayedexpansion
set BAD=0
if not defined TEMP exit /b 1
set "T=%TEMP%\wxe batch %RANDOM%-%RANDOM%"
if exist "%T%" exit /b 1
md "%T%\a\b" || exit /b 1

set A=Hello World
if not "%A:~0,5%/%A:World=Moon%/%A:~-5%/%A:~2,-3%"=="Hello/Hello Moon/World/llo Wo" call :bad parts
set /a N=(3+4)*2 - 10/3, M=N*2
if not %N%/%M%==11/22 call :bad calculation
if /i not "abc"=="ABC" call :bad case
if 10 LSS 9 call :bad compare
if "%~nx0"=="" call :bad name
if not defined A (call :bad defined) else if defined NOTHERE call :bad notdefined
set S=
for %%i in (a b "c d") do set S=!S!%%~i;
if not "%S%"=="a b;" if not "%S%"=="a;b;c d;" call :bad list
set S=
for /l %%n in (1,2,7) do (
  if %%n==3 (
    set S=!S!three
  ) else if %%n==7 (set S=!S!seven) else (
    set S=!S!%%n
  )
)
if not "%S%"=="1three5seven" call :bad loop
call :sub x "y z"
if not %ERRORLEVEL%==5 call :bad sub
if not "%R%"=="x-y z" call :bad arguments

echo one> "%T%\1.txt"
(echo two& echo three) >> "%T%\1.txt"
copy "%T%\1.txt" "%T%\2.dat" >nul && ren "%T%\2.dat" 3.dat
if not exist "%T%\3.dat" call :bad copy
move "%T%\3.dat" "%T%\a" >nul
if not exist "%T%\a\*.dat" call :bad move
set S=
for %%f in ("%T%\*.txt") do set S=!S!%%~nxf
if not "%S%"=="1.txt" call :bad files
del "%T%\*.txt"
if exist "%T%\1.txt" call :bad del
pushd "%T%\a" && popd
cd /d "%T%\a"
if not "%CD%"=="%T%\a" call :bad cd
cd ..\..

rem Programs, the way the packages of Steam write it
start /w "" "%SystemRoot%\System32\cmd" /c exit 3010
IF NOT %ERRORLEVEL% == 3010 call :bad start
start /w "" "%~f0" child "two words"
IF NOT %ERRORLEVEL% == 7 call :bad batch
"%SystemRoot%\SysWOW64\cmd.exe" /c ""%~f0" child "two words""
IF NOT %ERRORLEVEL% == 7 call :bad narrow
nosuchprogram 2>nul && call :bad missing
if not %ERRORLEVEL%==9009 call :bad unknown
cmd /c exit 0 || call :bad zero
cmd /v:on /c ""%~f0" late"
if not %ERRORLEVEL%==9 call :bad late

rem A cleanup script must actually wait. Prefix the seconds with 1 to avoid octal.
set BEFORE=1%TIME:~6,2%
timeout /t 2 /nobreak >nul
if not %ERRORLEVEL%==0 call :bad timeout
set /a ELAPSED=(1%TIME:~6,2%-BEFORE+60)%%60
if %ELAPSED% LSS 2 call :bad wait
timeout /t 2x /nobreak 2>nul
if not %ERRORLEVEL%==1 call :bad number
timeout /t 2>nul
if not %ERRORLEVEL%==1 call :bad missing-value
timeout /t 0 /t 0 2>nul
if not %ERRORLEVEL%==1 call :bad repeated-switch
timeout /t 0 /unknown 2>nul
if not %ERRORLEVEL%==1 call :bad unknown-switch
TIMEOUT /T 0 /NOBREAK >nul
if not %ERRORLEVEL%==0 call :bad timeout-zero

rem Bare (goto) runs the rest of this line but skips the next one.
echo ^(goto^) 2^>nul ^& del "%%~f0">"%T%\cleanup.cmd"
echo exit /b 77>>"%T%\cleanup.cmd"
call "%T%\cleanup.cmd"
if not %ERRORLEVEL%==0 call :bad cleanup-status
if exist "%T%\cleanup.cmd" call :bad cleanup-file
rem Suppressing command echo must not change the command chain.
echo @^(goto^) 2^>nul ^& del "%%~f0">"%T%\quiet.cmd"
echo exit /b 78>>"%T%\quiet.cmd"
call "%T%\quiet.cmd"
if not %ERRORLEVEL%==0 call :bad quiet-status
if exist "%T%\quiet.cmd" call :bad quiet-file
rem A skipped group cannot revive a chain that an ungrouped goto stopped.
call :skipgroup
if not %ERRORLEVEL%==1 call :bad skipped-group
rem A normal exit /b must still skip the rest of the line.
call :leave
if not %ERRORLEVEL%==31 call :bad leave
rd /s /q "%T%"
if exist "%T%" call :bad rd
goto end
echo BAD goto
set BAD=1

:skipgroup
goto 2>nul & (exit /b 91) & exit /b 92
exit /b 93
:leave
(exit /b 31) & exit /b 99
:sub
set R=%1-%~2
exit /b 5
:bad
echo BAD %1 [%S%] %ERRORLEVEL%
set BAD=1
exit /b 1

:end
if %BAD%==0 (echo caret ^& sign ^(ok^) 100%%) else exit /b 1
EXIT /B 42
