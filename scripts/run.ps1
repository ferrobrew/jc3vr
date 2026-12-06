# Native Windows build: compile the payload + injector and run the injector.
# The injector loads jc3vr_payload.dll from its own directory.
cargo build --target x86_64-pc-windows-msvc -p jc3vr_payload
if (-not $?) {
    Write-Error "Failed to build jc3vr_payload"
    exit 1
}

cargo build --target x86_64-pc-windows-msvc -p jc3vr_injector
if (-not $?) {
    Write-Error "Failed to build jc3vr_injector"
    exit 1
}

# The payload loads its shipped files from the injector's current directory, the workspace root
# here, so editing a data/<subject>/*.toml file applies live; see docs/mod/tuning.md.
& "./target/x86_64-pc-windows-msvc/debug/jc3vr_injector.exe" @args
