@echo off
rem Pembangun Phoron. Tanpa argumen = build Release ke dist\.
rem   build.bat          - build Release, salin Phoron.exe ke dist\
rem   build.bat debug    - build Debug
rem   build.bat test     - build lalu jalankan harness uji
rem   build.bat ui       - uji asap antarmuka lewat UI Automation (butuh phorond.exe)
rem   build.bat run      - build Debug lalu jalankan aplikasinya
rem   build.bat clean    - buang bin/obj/dist
rem Uji yang menyalakan Apache/MySQL sungguhan milik daemon Rust: cargo test di daemon\.
setlocal
set ROOT=%~dp0
set ROOT=%ROOT:~0,-1%
cd /d "%ROOT%"

rem Ikon TIDAK disimpan di repo - ia dirakit dari assets\phoron-logo.png. Pada
rem klon bersih berkasnya belum ada, sedangkan ApplicationIcon di csproj
rem membutuhkannya, jadi dirakit di sini sebelum apa pun dibangun. Ikon juga
rem dirakit ulang kalau logonya lebih baru: kalau hanya diperiksa ada/tidaknya,
rem ikon lama yang tertinggal di disk terus dipakai setelah logo diganti.
if /i not "%1"=="clean" if exist "assets\phoron-logo.png" (
    powershell -NoProfile -ExecutionPolicy Bypass -Command "$i = 'assets\phoron.ico'; if ((Test-Path $i) -and (Get-Item $i).LastWriteTime -ge (Get-Item 'assets\phoron-logo.png').LastWriteTime) { exit 0 }; Write-Host '== Merakit ikon dari logo =='; & '.\assets\make_icon.ps1'; exit $(if ($?) { 0 } else { 1 })" || goto :err
)

if /i "%1"=="clean" goto :clean
if /i "%1"=="test" goto :test
if /i "%1"=="ui" goto :ui
if /i "%1"=="run" goto :run
if /i "%1"=="debug" goto :debug

echo == Build Release ==
dotnet build "src\Phoron.App\Phoron.App.csproj" -c Release --nologo || goto :err
if not exist "dist" mkdir "dist"
copy /y "src\Phoron.App\bin\Release\net48\Phoron.exe" "dist\Phoron.exe" >nul || goto :err
rem Berkas .config (174 byte) menyatakan runtime yang dibutuhkan. Tanpa itu, di
rem komputer yang hanya punya .NET Framework 4.0-4.7 aplikasinya tetap mulai
rem lalu gagal di tengah dengan galat yang tidak menjelaskan apa pun.
copy /y "src\Phoron.App\bin\Release\net48\Phoron.exe.config" "dist\Phoron.exe.config" >nul || goto :err
rem Daemon Rust: memegang ikon baki dan layanan. Phoron.exe hanya kliennya dan
rem menolak berjalan tanpa phorond.exe di sampingnya (Core C# dalam-proses
rem sudah dipensiunkan), jadi keduanya selalu dikirim bersama.
echo == Build phorond (Rust) ==
pushd daemon
cargo build --release -p phorond || (popd & goto :err)
popd
copy /y "daemon\target\release\phorond.exe" "dist\phorond.exe" >nul || goto :err
echo.
echo Selesai: %ROOT%\dist\Phoron.exe
for %%F in ("dist\Phoron.exe") do echo Ukuran: %%~zF bytes
for %%F in ("dist\phorond.exe") do echo Ukuran phorond.exe: %%~zF bytes
goto :done

:debug
dotnet build "src\Phoron.App\Phoron.App.csproj" -c Debug --nologo || goto :err
goto :done

:test
rem Proyek App ikut dibangun walau harness tidak memerlukannya. Phoron.Tests
rem hanya merujuk Phoron.Core, jadi tanpa baris ini galat kompilasi di lapisan
rem UI lolos sepenuhnya - uji dilaporkan "semua lulus" padahal aplikasinya
rem sendiri tidak bisa dibangun. Itu pernah terjadi.
dotnet build "src\Phoron.App\Phoron.App.csproj" -c Debug --nologo || goto :err
dotnet build "src\Phoron.Tests\Phoron.Tests.csproj" -c Debug --nologo || goto :err
"src\Phoron.Tests\bin\Debug\net48\Phoron.Tests.exe" || goto :err
goto :done

:ui
rem Phoron.exe sungguhan + phorond dikendalikan lewat UI Automation, terpisah dari
rem Phoron yang sedang dipakai (pipe/mutex/akar uji). phorond: PHORON_DAEMON_EXE atau
rem di sebelah Phoron.exe; tanpa cargo, pakai yang terpasang:
rem   set PHORON_DAEMON_EXE=C:\Phoron\phorond.exe ^&^& build.bat ui
dotnet build "Phoron.sln" -c Debug --nologo || goto :err
"src\Phoron.Tests\bin\Debug\net48\Phoron.Tests.exe" ui || goto :err
goto :done

:run
dotnet build "src\Phoron.App\Phoron.App.csproj" -c Debug --nologo || goto :err
start "" "src\Phoron.App\bin\Debug\net48\Phoron.exe"
goto :done

:clean
for /d %%D in (src\*) do (
    if exist "%%D\bin" rd /s /q "%%D\bin"
    if exist "%%D\obj" rd /s /q "%%D\obj"
)
if exist dist rd /s /q dist
echo Bersih.
goto :done

:err
echo.
echo GAGAL.
if not "%PHORON_NOPAUSE%"=="1" pause
exit /b 1

:done
if not "%PHORON_NOPAUSE%"=="1" pause
exit /b 0
