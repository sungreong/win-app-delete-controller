# App Removal Manager

App Removal Manager is a small Windows desktop tool for finding, reviewing, and launching uninstall commands registered in Windows.

It is built with Rust and egui, and reads the standard Windows Uninstall registry entries from HKLM and HKCU.

[한국어 README](README.md)

![App Removal Manager screenshot](docs/screenshots/main.png)

## Background

Removing apps on Windows can be more awkward than it first appears.

- App removal entries are spread across different Windows views and registry locations.
- It is hard to select and process multiple apps in one flow.
- Important metadata such as publisher, install location, size, install date, and uninstall command is not easy to compare in one place.
- Some uninstallers fail unless they are launched with administrator permission.
- Some entries are marked with `NoRemove`, but it is not always obvious whether that means “impossible to remove” or “restricted and risky.”
- After launching an uninstaller, you often still need to manually check whether the app disappeared from the Windows app list.

This project was built to reduce those frictions. It does not blindly delete apps. Instead, it acts as a controller for discovering registered uninstall commands, reviewing them carefully, launching them, and checking the result afterward.

## Features

- Scan installed apps from Windows Uninstall registry keys.
- Search by app name, publisher, version, install location, registry path, size, and install date.
- Filter by publisher, uninstall readiness, hidden system entries, and remove-restricted entries.
- Sort by app name, publisher, version, estimated size, install date, or uninstall readiness using the sort menu or a column header. Missing values and unrecognized dates appear at the end in both directions.
- Resize table columns by dragging header boundaries.
- Click an app name to select it or use the header checkbox to toggle eligible apps on the current page. Selection persists across pages and filters.
- Check the selection count, off-page count and estimated total below the table. A trailing `+` indicates that some sizes are unknown.
- Review all commands before running them in sequence or retrying a job. The app checks the registered name, command and removal restrictions again before each launch.
- Convert MSI install commands such as `MsiExec.exe /I{...}` into uninstall commands using `/X{...}`.
- Detect commands that need elevation and retry them through Windows UAC.
- Re-scan after uninstall commands exit to verify whether the app disappeared from the Windows app list.
- Save filters, sort preferences, and display settings under `%APPDATA%\AppRemovalManager\settings.ini`.

The install date comes from the Windows uninstall registry's `InstallDate` entry. For MSI apps, this date may reflect a patch or repair. [Microsoft Learn](https://learn.microsoft.com/en-us/windows/win32/msi/uninstall-registry-key)

Use **Ctrl+F** to focus search, **Esc** to clear the focused search field, and **F5** to refresh the list. Reset clears search and filters.

An available executable does not guarantee that the file is trusted or that removal will succeed. Incomplete registry scans may leave removal unconfirmed.

## Typical Workflow

1. Search or filter the app list.
2. Review publisher, version, size, install date, and readiness status.
3. Select one or more apps from the current page.
4. Confirm the uninstall commands.
5. Let Windows or the vendor uninstaller complete the removal.
6. Check the job status to see whether the app disappeared from the Windows uninstall list.

## Open an app before removal

Select one app and use the open button in the footer. Expand selection details to open individual apps, or click the status to access diagnostics. The folder button opens an identified installation directory in Explorer.

For supported Chrome, Whale and Edge web apps, the launcher passes only the profile and app ID. Native apps use a local executable identified from the icon or installation directory. Opening is disabled when the application executable cannot be identified. Removal readiness refers to the uninstaller.

## Diagnostics and cleanup

Click a status in the rightmost column to inspect the original command and available actions.

- For supported Whale, Chrome and Edge web apps, review a replacement browser path with the same profile and app ID. This never rewrites the original command.
- Some restricted registrations offer individual review of a dedicated vendor uninstaller. The tool keeps NoRemove intact and excludes system components, MSI and shell launchers from this option.
- For missing uninstallers, eligible leaf registrations can be backed up and removed from the list if Windows grants delete access. Changes under HKLM affect all users. This does not uninstall the program.
- An exact, dedicated installation folder under LocalAppData Programs can be quarantined when the uninstaller is missing or removal has been confirmed. After confirmed removal, the jobs dialog also offers a scan for Cache, Code Cache and GPUCache in matching per-user application folders.

Review every proposed path. Folder names do not prove ownership. Moving a folder also moves any personal files inside it and does not remove drivers or services. Quarantine does not free disk space. The tool does not recursively erase an application tree.

Backups are stored by operation under `%LOCALAPPDATA%\AppRemovalManager\Backups`. Use `original-path.txt` to restore a folder without overwriting a newer installation. Inspect `registration.reg` and check for conflicts before importing it to restore a saved registry entry.

## Security Product False Positives

Scanning does not execute uninstall or cleanup actions. Each cleanup requires a separate confirmation.

Security products may still treat the following behavior as sensitive:

- Scanning installed apps and uninstall commands from the registry.
- Launching external uninstallers selected by the user.
- Retrying uninstall commands through Windows UAC when administrator permission is required.

The most practical way to reduce false positives is to code-sign the release executable and installer, scan the built files with a service such as VirusTotal before release, and submit false-positive samples to vendors such as ESTsecurity/ALYac and Microsoft Defender. The release page should also describe the app as a registered uninstall-command manager, not a force-deletion tool, and link to the source repository.

## Run From Source

```powershell
cargo run
```

## Build

```powershell
cargo build --release
```

The executable is created at:

```powershell
.\target\release\app_removal_manager.exe
```

## Build the Installer

Install NSIS 3.x or extract it under `tools\nsis`, then run the build script:

```powershell
.\build-setup.ps1
```

The installer is created at:

```powershell
.\dist\AppRemovalManagerSetup.exe
```

The build produces a versioned installer such as `dist\AppRemovalManagerSetup-v0.2.0.exe` and an identical `dist\AppRemovalManagerSetup.exe`. Both the app and the installer use the version from `Cargo.toml`.

The opening screen shows the installed version, the incoming version and the destination. Existing per-user NSIS installations are updated or reinstalled in place. Setup stops if a newer version is installed. Close App Removal Manager if it is running. Setup checks the file every second and enables the button when it can proceed.

The installer copies the app for the current user and creates shortcuts.

- Install directory: `%LOCALAPPDATA%\Programs\AppRemovalManager`
- Install directory can be changed in the installer
- Desktop shortcut
- Start Menu shortcut
- Start Menu uninstall shortcut
- Windows app-list uninstall entry

You can also run the app without installing:

```powershell
.\target\release\app_removal_manager.exe
```

## Release Package

The repository ignores generated executables and zip files. For GitHub releases, build locally and upload the generated package as a release asset instead of committing it to the repository.

Common local installer file:

- `dist\AppRemovalManagerSetup.exe`

The installer leaves earlier MSI installations in place. Check the version in Windows Installed apps before removing an older copy separately.

## Development

Run tests:

```powershell
cargo test
```

Check formatting:

```powershell
cargo fmt -- --check
```

## Notes

- This project targets Windows.
- Administrator permission is requested only when a specific uninstall command requires elevation.
- Uninstall verification is based on whether the app still appears in the Windows Uninstall registry list.
