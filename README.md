# W2R Kill Counter

**Unit Veterancy** tracks kills for individual units and completed Guard and Cannon Towers in Warcraft II Remastered. Select a unit or one of these towers to see its kill count and rank badge in the unit panel. A confirmed killing blow earns one kill. Ranks progress from Recruit to Soldier, Veteran, and Elite as kills add up.

This is a plugin for [W2R Mod Loader](https://github.com/hastinbe/w2r-mod-loader-releases/releases/latest). It adds a display only. Unit stats, combat rules, and match networking are unaffected.

## Install the test build

For Warcraft II Remastered **1.0.2.3117**, use Unit Veterancy **0.2.12** with W2R core **2.310.0** or a newer core for that build. Update the core before installing the plugin. Builds **1.0.2.3110** and **1.0.2.2818** remain supported with matching cores starting at **2.254.0** and **2.15.2**, respectively.

1. Close Warcraft II Remastered. If you haven't set up the loader yet, download and run `W2R-Mod-Loader-Setup.exe`, then open W2R Mod Loader and choose **Install the mod and plugins** on the **Home** page. [Download W2R Mod Loader](https://github.com/hastinbe/w2r-mod-loader-releases/releases/latest)
2. Download the prebuilt plugin ZIP and keep it intact. [Download Unit Veterancy 0.2.12](https://github.com/guffzilla/W2RKillCounter/releases/download/v0.2.12/w2r-unit-veterancy-0.2.12.zip)
3. In W2R Mod Loader, open **Settings** and enable **Allow native plugins (DLLs) from files**.
4. Open **Installed → Install from file** and select `w2r-unit-veterancy-0.2.12.zip`. Review and approve `game.read` and `hooks.raw` when prompted.
5. Confirm **Unit Veterancy** is enabled under **Installed**, then launch Warcraft II through Battle.net. In a custom game, select a fresh unit or a newly completed Guard or Cannon Tower. It starts at **Recruit** with **0 kills**. Its first confirmed kill promotes it to **Soldier**.

Use **Install from file** again to update an earlier version. To turn the plugin off, disable **Unit Veterancy** in the manager and relaunch War2. [Report test results or problems](https://github.com/guffzilla/W2RKillCounter/issues)

## Ranks and supported modes

| Confirmed kills | Rank | Badge |
| ---: | --- | --- |
| 0 | Recruit | One copper chevron |
| 1–2 | Soldier | Two silver chevrons |
| 3–5 | Veteran | Three gold chevrons |
| 6+ | Elite | A gold crown and three chevrons |

The readout is designed for single-player, multiplayer, observer mode, and replay playback. In live games you can inspect your own units and visible enemy units. Starting in 0.2.10, completed Human and Orc Guard Towers and Cannon Towers also show their individual kill count and rank. Groups, neutral units, and other buildings are excluded. Other players can join without the plugin. Live multiplayer and replay kill counting are still being tested.

## Build the install package from source

Building requires Rust **1.85** or newer and the Visual Studio C++ build tools. Run these commands in PowerShell from the repository root.

```powershell
rustup target add i686-pc-windows-msvc
cargo build --locked --release --target i686-pc-windows-msvc

$version = (Get-Content plugin.json -Raw | ConvertFrom-Json).version
New-Item -ItemType Directory -Path dist -Force | Out-Null
Compress-Archive -LiteralPath @(
    'plugin.json',
    'target/i686-pc-windows-msvc/release/w2r_unit_veterancy.dll',
    'README.md',
    'LICENSE'
) -DestinationPath "dist/w2r-unit-veterancy-$version.zip" -Force
```

Install the ZIP from `dist` using the [same steps as the test build](#install-the-test-build).

## How it works

1. **Attribute the killing blow.** War2's kill-credit routine supplies a player and a victim. The plugin observes the surrounding damage call to identify the attacker. When the two calls agree on the victim, the plugin adds one kill to that attacker. It skips building and neutral victims, same-owner casualties, and deaths without a matching attacker.
2. **Track the unit for the match.** Counters live in memory, keyed by unit and owner. Unit creation clears records for recycled unit slots. Starting a new match or replay clears the previous counts. A replay rebuilds counts from the combat events the game plays back.
3. **Draw the readout.** The plugin identifies the unit shown in War2's single-unit panel and confirms that its creation serial appears in the SDK's visibility-filtered unit list. It draws the 12-pixel badge and caption using War2's own HUD renderer. The build embeds the badges from [the source artwork](assets/rank-icons.png).

The loader permissions are `game.read`, for visible unit data, and `hooks.raw`, for the build-specific combat and HUD hooks. Hooks call through to War2's original functions. The manifest declares `affects_simulation: false`. The plugin uses the [W2R SDK](https://github.com/hastinbe/w2r-sdk) pinned in `Cargo.lock`. The HUD layout reference is [wc2r-plus](https://github.com/Luxray997/wc2r-plus/blob/main/src/target/struct_offsets.h).

## Test and troubleshoot

```powershell
cargo test --locked
cargo test --locked --target i686-pc-windows-msvc
cargo clippy --locked --target i686-pc-windows-msvc --all-targets -- -D warnings
```

For an in-game check, select one Footman or Grunt, land a killing blow, and look for `Soldier  1 kill` above Armor. Check a spellcaster to make sure Magic stays readable. Select another unit and verify it has its own count. Check a visible computer-controlled unit and repeat in a multiplayer match and a replay. Check Classic and HD for spacing. Live multiplayer and replay kill attribution are still pending in-game validation.

If the readout is missing, look for `Unit Veterancy ready` or an error mentioning `w2r-unit-veterancy` in `%USERPROFILE%\Saved Games\Warcraft2Remastered\w2r\logs\w2r.log`. A supported game build and both capabilities are required.

## License

[MIT](LICENSE).
