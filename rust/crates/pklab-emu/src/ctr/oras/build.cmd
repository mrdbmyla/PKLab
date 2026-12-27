@echo off
setlocal
set "bin=%LOCALAPPDATA%\Temp\opencode\arm-toolchain-xpack-15.2.1-1.1\xpack-arm-none-eabi-gcc-15.2.1-1.1\bin"
set "elf=%LOCALAPPDATA%\Temp\opencode\pklab-oras.elf"
pushd "%~dp0"
"%bin%\arm-none-eabi-gcc.exe" -mcpu=mpcore -marm -mfpu=vfp -mfloat-abi=softfp -Os -ffreestanding -fno-strict-aliasing -nostdlib -Wall -Wextra -Werror -T avatar.ld entry.S avatar.c -o "%elf%"
if errorlevel 1 exit /b 1
"%bin%\arm-none-eabi-objcopy.exe" -O binary "%elf%" avatar.bin
if errorlevel 1 exit /b 1
"%bin%\arm-none-eabi-size.exe" "%elf%"
popd
