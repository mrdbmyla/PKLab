@echo off
setlocal
set "bin=%LOCALAPPDATA%\Temp\opencode\arm-toolchain-xpack-15.2.1-1.1\xpack-arm-none-eabi-gcc-15.2.1-1.1\bin"
pushd "%~dp0"
call :one us gen7.S 0x5b9a00 || exit /b 1
call :one um gen7.S 0x5b9a00 || exit /b 1
call :one s gen7.S 0x595800 || exit /b 1
call :one x gen6.S 0x53bf00 || exit /b 1
call :one or gen6.S 0x579700 || exit /b 1
popd
exit /b 0
:one
set "elf=%TEMP%\pklab-pc-%1.elf"
"%bin%\arm-none-eabi-gcc.exe" -mcpu=mpcore -marm -nostdlib -DGAME=\"%1.h\" -Ttext=%3 -Wl,-e,stub %2 -o "%elf%" || exit /b 1
"%bin%\arm-none-eabi-objcopy.exe" -O binary -j .text "%elf%" %1.bin || exit /b 1
exit /b 0
