# Run the free demo

Install stable Rust (edition 2024), Cargo and Git. Only the fixture harness needs Python (3.10+). It creates a temporary Git repository, makes a local baseline commit there, starts a scripted HTTP server on loopback, runs the binary and checks the results. No key or external inference is needed. The first Cargo build may fetch dependencies.

```sh
git clone https://github.com/gojodennis/CodeDeer.git
cd CodeDeer
```

## PowerShell

```powershell
cargo build --locked
.\target\debug\codedeer.exe --help
python fixtures/demo.py
$rc = (Resolve-Path .\target\debug\codedeer.exe).Path
```

## Linux

```sh
cargo build --locked
./target/debug/codedeer --help
python3 fixtures/demo.py
rc="$PWD/target/debug/codedeer"
```

## Inspect the results

The demo prints an artifact directory. It contains the working tree in `repo/`, the diff, `claims.json`, individual run directories, JSON reports and `offline.md`. The scripted server exits after the demo. To inspect a saved result in PowerShell, substitute the printed path below.

```powershell
$demo = 'C:\replace-with-printed-path'
Set-Location "$demo\repo"
$run = Get-Content -Raw "$demo\verify.json" | ConvertFrom-Json
$receipt = Join-Path $run.directory 'claim-F001.json'
& $rc explain $receipt
& $rc recheck $receipt
& $rc verify "$demo\claims.json" --offline --format markdown
```

[Back to the guides](README.md)
