@echo off
setlocal
set "bin=%LOCALAPPDATA%\Temp\opencode\arm-toolchain-xpack-15.2.1-1.1\xpack-arm-none-eabi-gcc-15.2.1-1.1\bin"
pushd "%~dp0"
call :one or 0x006af000 0x00108a48 avatar.c || exit /b 1
call :one as 0x006af000 0x00108a48 avatar.c || exit /b 1
call :one y 0x00661000 0x00108a88 avatar.c || exit /b 1
call :one s 0x006a4000 0x003a3958 alola.c || exit /b 1
call :one us 0x006d5000 0x003b2ae0 alola.c || exit /b 1
popd
exit /b 0
:one
set "elf=%LOCALAPPDATA%\Temp\opencode\pklab-%1.elf"
"%bin%\arm-none-eabi-gcc.exe" -mcpu=mpcore -marm -mfpu=vfp -mfloat-abi=softfp -Os -ffreestanding -fno-strict-aliasing -nostdlib -Wall -Wextra -Werror -DGAME=\"%1.h\" -DPAGE=%2 -DHOOK=%3 -Wl,--defsym=PAGE=%2 -T avatar.ld entry.S %4 -o "%elf%" || exit /b 1
"%bin%\arm-none-eabi-objcopy.exe" -O binary "%elf%" %1.bin || exit /b 1
"%bin%\arm-none-eabi-size.exe" "%elf%"
exit /b 0
