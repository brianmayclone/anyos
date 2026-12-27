@ECHO OFF
rem SPDX-License-Identifier: MIT
rem Batch files and cmd.exe commands. Ends with 42, or with 1 and a line for each mistake.
if "%~1"=="child" if "%~2"=="two words" exit 7
if "%~1"=="child" exit 8
if "%~1"=="late" set Q=1& set Q=2& if !Q!==2 exit 9
if "%~1"=="late" exit 8
setlocal enabledelayedexpansion
set BAD=0
set "T=%TEMP%\wxe batch"
if exist "%T%" rd /s /q "%T%"
md "%T%\a\b" || call :bad md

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
rd /s /q "%T%"
if exist "%T%" call :bad rd
goto end
echo BAD goto
set BAD=1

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
