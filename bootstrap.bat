@echo off
setlocal
cd /d "%~dp0"
for %%T in (cargo rustc ssh ssh-keygen ssh-keyscan sftp tar) do (
    where %%T >nul 2>&1
    if errorlevel 1 (
        echo BLOCKED: %%T not installed or not on PATH.
        echo Install Rust stable MSVC toolchain, Visual Studio Build Tools C++ and Windows OpenSSH Client as required.
        exit /b 2
    )
)
cargo --version
rustc --version
echo Tools available. Cargo will resolve dependencies on the first build.
