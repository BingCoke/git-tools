@echo off
REM Simple build script for Windows

echo Building for Windows...
echo.

cargo build --release
if errorlevel 1 (
    echo Build failed
    pause
    exit /b 1
)

echo.
echo Copying to dist...
if not exist "dist" mkdir "dist"
copy /Y target\release\git.exe dist\
copy /Y target\release\git-wrapper.exe dist\
copy /Y target\release\git-clone.exe dist\

echo.
echo Build complete!
dir dist
echo.
pause
