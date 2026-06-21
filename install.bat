@echo off
REM Quick setup script for git-wrapper

echo ========================================
echo Git Wrapper Quick Setup
echo ========================================
echo.

REM Check if files exist
if not exist "dist\git.exe" (
    echo Error: dist\git.exe not found
    echo Please run build.bat first
    pause
    exit /b 1
)

if not exist "dist\git-wrapper.exe" (
    echo Error: dist\git-wrapper.exe not found
    echo Please run build.bat first
    pause
    exit /b 1
)

if not exist "dist\git-clone.exe" (
    echo Error: dist\git-clone.exe not found
    echo Please run build.bat first
    pause
    exit /b 1
)

echo Files found:
dir dist\*.exe
echo.

REM Ask for installation directory
set "INSTALL_DIR=C:\tools\git-wrapper"
set /p "INSTALL_DIR=Enter installation directory [%INSTALL_DIR%]: "

echo.
echo Installing to: %INSTALL_DIR%
echo.

REM Create directory
if not exist "%INSTALL_DIR%" mkdir "%INSTALL_DIR%"

REM Copy files
echo Copying files...
copy /Y dist\git.exe "%INSTALL_DIR%\"
copy /Y dist\git-wrapper.exe "%INSTALL_DIR%\"
copy /Y dist\git-clone.exe "%INSTALL_DIR%\"

echo.
echo Files installed successfully!
echo.

REM Ask for original git path
set "ORIGINAL_GIT=C:\Program Files\Git\bin\git.exe"
set /p "ORIGINAL_GIT=Enter path to original git.exe [%ORIGINAL_GIT%]: "

REM Set environment variable
echo.
echo Setting ORIGINAL_GIT_EXE environment variable...
setx ORIGINAL_GIT_EXE "%ORIGINAL_GIT%"

echo.
echo ========================================
echo Installation Complete!
echo ========================================
echo.
echo Next steps:
echo.
echo 1. Add %INSTALL_DIR% to your PATH (at the beginning)
echo    Run this in PowerShell (Admin):
echo.
echo    $env:PATH = "%INSTALL_DIR%;" + $env:PATH
echo.
echo    Or permanently:
echo    [Environment]::SetEnvironmentVariable("Path", "%INSTALL_DIR%;" + [Environment]::GetEnvironmentVariable("Path", "Machine"), "Machine")
echo.
echo 2. (Optional) Set GITHUB_TOKEN for push operations:
echo    setx GITHUB_TOKEN "ghp_your_token_here"
echo.
echo 3. Restart your terminal and test:
echo    git clone https://github.com/neovim/neovim.git test
echo.
echo See INSTALL.md for detailed instructions.
echo.

pause
